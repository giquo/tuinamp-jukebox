//! Playing a station: HTTP in, samples out.
//!
//! Two background threads per station:
//!
//! ```text
//!  network thread                     decoder thread            audio thread
//!  ureq ─▶ IcyReader ─┬─ chunks ─▶ Pipe ─▶ decoder ─▶ Sink ─▶ queue ─▶ LiveSource
//!  (or hls)  (titles) └─▶ Recorder (back buffer, file)
//! ```
//!
//! - The **network thread** reads the stream. Stations mix the song title
//!   into it every so often (the "ICY" protocol, from SHOUTcast);
//!   `IcyReader` takes those bits out, so the rest is pure audio. Each
//!   chunk goes to the recorder and on to the decoder. An HLS station
//!   (`.m3u8`) comes in pieces instead: `hls` fetches them and sends on
//!   the audio inside, so the rest is the same.
//! - The **decoder thread** reads a `Pipe`: a reader that waits for the
//!   next chunk. Decoding may wait on the network, and the audio thread
//!   must never wait, so it happens here, and finished samples go into
//!   `queue`. The first bytes say which decoder: `aac` for AAC (HE-AAC
//!   too), `opus` for Ogg Opus, and for the rest (MP3, Vorbis, FLAC) the
//!   same decoder as for files.
//! - `LiveSource`, on rodio's audio thread, only takes samples from the
//!   queue. If the network falls behind and the queue runs dry, it plays
//!   silence until a second of audio has piled up again ("Buffering…").
//!
//! The UI holds a `Stream`. Dropping it tells both threads to stop.

use std::{
    collections::VecDeque,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::Duration,
};

use rodio::{ChannelCount, Decoder, Sample, SampleRate, Source, source::SeekError};

use super::{
    aac, hls, opus,
    record::{self, Recorder},
};

/// Seconds of audio to collect before starting, and again after running dry.
const PREBUFFER_SECS: f32 = 1.5;
const REBUFFER_SECS: f32 = 1.0;
/// The decoder stays at most this far ahead of the speakers.
const QUEUE_MAX_SECS: u32 = 10;
/// Most bytes `Pipe` hands the decoder per read.
const PIPE_READ_MAX: usize = 2048;
/// Bytes looked at to tell the format: several frames, even at 320 kbps.
/// More would hold up a slow station's start.
const SNIFF_BYTES: usize = 4 * 1024;
/// Samples the decoders hand over at a time.
const BATCH: usize = 4096;
/// Stations that send more than this when we asked for a playlist are
/// probably sending audio after all.
const PLAYLIST_MAX_BYTES: u64 = 64 * 1024;

/// What the station says about itself, from the response headers.
#[derive(Clone, Default)]
pub struct Info {
    /// Content-Type, like "audio/mpeg".
    pub mime: String,
    /// kbps, from `icy-br` (an HLS station's is its playlist's).
    pub bitrate: Option<u32>,
    /// What the decoder found, when it says more than `mime`: "HE-AAC",
    /// "Opus", with "HLS · " in front for an HLS station.
    pub codec: Option<String>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// Response headers are in and audio is arriving.
    connected: AtomicBool,
    /// No more samples are coming (the station hung up, or we stopped).
    decoder_done: AtomicBool,
    /// `LiveSource` ran dry and is waiting for more.
    buffering: AtomicBool,
    error: Mutex<Option<String>>,
    /// A recording that failed (disk full...). The station keeps playing.
    record_error: Mutex<Option<String>>,
    title: Mutex<Option<String>>,
    info: Mutex<Info>,
    /// What the decoder found ("HE-AAC"), and what the stream came in
    /// ("HLS"): together they make `Info::codec`.
    codec: Mutex<Option<String>>,
    transport: Mutex<Option<String>>,
    /// Decoded samples, interleaved (left, right, left...).
    queue: Mutex<VecDeque<Sample>>,
    /// Set by the decoder thread once it knows.
    format: Mutex<Option<(ChannelCount, SampleRate)>>,
    /// Bytes of the stream the decoder has read, and samples it has made
    /// of them: together they say how many bytes a second of audio takes.
    consumed: Arc<AtomicU64>,
    decoded: AtomicU64,
    recorder: Mutex<Option<Recorder>>,
}

impl Shared {
    fn fail(&self, msg: String) {
        let mut e = self.error.lock().unwrap();
        if e.is_none() && !self.stop.load(Ordering::Relaxed) {
            *e = Some(msg);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Samples per second, all channels together.
    fn rate(&self) -> Option<f32> {
        let (ch, rate) = (*self.format.lock().unwrap())?;
        Some(ch.get() as f32 * rate.get() as f32)
    }
}

pub struct Stream {
    shared: Arc<Shared>,
}

impl Stream {
    /// Connect to `url` on a background thread. `back_minutes` is how much
    /// of the stream to keep for recording from a few minutes back.
    pub fn start(url: String, back_minutes: u32) -> Self {
        let shared = Arc::new(Shared::default());
        *shared.recorder.lock().unwrap() = Some(Recorder::new(back_minutes));
        let s = shared.clone();
        thread::spawn(move || {
            if let Err(e) = network(&url, &s) {
                s.fail(e);
            }
            // Ends the decoder too: its pipe sees the end of the stream.
        });
        Self { shared }
    }

    /// Play what `reader` gives, through the same decoder thread and
    /// queue as a station: for a YouTube song that's still downloading
    /// (`youtube::Growing`). Unlike a station it has an end, which is
    /// where the song ends. `mime` tells the decoder the format.
    pub fn from_reader(reader: impl Read + Send + 'static, mime: &str) -> Self {
        let shared = Arc::new(Shared::default());
        shared.connected.store(true, Ordering::Relaxed);
        shared.info.lock().unwrap().mime = mime.to_string();
        let (s, mime) = (shared.clone(), mime.to_string());
        thread::spawn(move || {
            let tx = spawn_decoder(&s, mime);
            if let Err(e) = pump(reader, None, &Feed { shared: &s, tx }, true) {
                s.fail(e);
            }
        });
        Self { shared }
    }

    pub fn connected(&self) -> bool {
        self.shared.connected.load(Ordering::Relaxed)
    }

    /// Enough audio decoded to start playing.
    pub fn ready(&self) -> bool {
        let Some(rate) = self.shared.rate() else {
            return false;
        };
        let have = self.shared.queue.lock().unwrap().len() as f32;
        have >= rate * PREBUFFER_SECS || self.shared.decoder_done.load(Ordering::Relaxed)
    }

    /// The source to hand to the player. Only once `ready`.
    pub fn source(&self) -> Option<LiveSource> {
        let (channels, rate) = (*self.shared.format.lock().unwrap())?;
        Some(LiveSource {
            shared: self.shared.clone(),
            channels,
            rate,
            frame: Vec::new(),
            next: 0,
            buffering: false,
            span_left: SPAN.div_ceil(channels.get() as usize) * channels.get() as usize,
        })
    }

    pub fn buffering(&self) -> bool {
        self.shared.buffering.load(Ordering::Relaxed)
    }

    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().unwrap().clone()
    }

    /// The song title the station sent last, if any.
    pub fn title(&self) -> Option<String> {
        self.shared.title.lock().unwrap().clone()
    }

    pub fn info(&self) -> Info {
        let mut info = self.shared.info.lock().unwrap().clone();
        let codec = self.shared.codec.lock().unwrap().clone();
        info.codec = match (self.shared.transport.lock().unwrap().clone(), codec) {
            (Some(t), Some(c)) => Some(format!("{t} · {c}")),
            (t, c) => t.or(c),
        };
        info
    }

    /// Start recording into `dir`. With `from_back`, from as far back as
    /// is kept in memory. Returns the file's path.
    pub fn start_recording(
        &self,
        dir: &std::path::Path,
        station: &str,
        from_back: bool,
    ) -> Result<std::path::PathBuf, String> {
        let mime = self.info().mime;
        let track = self.title();
        let from = if from_back {
            record::From::Back
        } else {
            record::From::Byte(self.audible_byte())
        };
        let mut rec = self.shared.recorder.lock().unwrap();
        let rec = rec.as_mut().ok_or("Not recording-capable")?;
        let ext = record::extension(&mime, rec.head());
        let path =
            record::recording_path(dir, station, track.as_deref(), &record::local_stamp(), ext);
        rec.start(path.clone(), from, ext)?;
        Ok(path)
    }

    /// The byte of the stream coming out of the speakers now. The network
    /// runs ahead of them: what's decoded and queued, plus what's still
    /// on its way to the decoder. Stations send a burst of several seconds
    /// when you tune in, so that can be a lot.
    fn audible_byte(&self) -> u64 {
        let s = &self.shared;
        let consumed = s.consumed.load(Ordering::Relaxed);
        let decoded = s.decoded.load(Ordering::Relaxed);
        let queued = s.queue.lock().unwrap().len() as u64;
        if decoded == 0 {
            return consumed;
        }
        // Bytes per sample, times the samples not heard yet.
        let unheard = (queued as f64 * consumed as f64 / decoded as f64) as u64;
        consumed.saturating_sub(unheard)
    }

    /// Finish the recording, returning the file it went to.
    pub fn stop_recording(&self) -> Option<std::path::PathBuf> {
        let end = self.audible_byte();
        self.shared
            .recorder
            .lock()
            .unwrap()
            .as_mut()?
            .stop(Some(end))
    }

    /// Why the recording stopped on its own, once.
    pub fn take_record_error(&self) -> Option<String> {
        self.shared.record_error.lock().unwrap().take()
    }

    pub fn recording(&self) -> Option<record::Status> {
        self.shared.recorder.lock().unwrap().as_ref()?.status()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // Close the file now, not whenever the network thread next wakes.
        self.stop_recording();
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

// ───────────────────────────── network ─────────────────────────────

fn network(url: &str, shared: &Arc<Shared>) -> Result<(), String> {
    let agent = agent();
    let resp = match open(&agent, url)? {
        Opened::Stream(resp) => *resp,
        Opened::Hls { url, playlist } => {
            // The pieces' format is only known once one is in; the
            // decoder tells from the bytes.
            shared.connected.store(true, Ordering::Relaxed);
            let tx = spawn_decoder(shared, String::new());
            return hls::play(&agent, url, playlist, &Feed { shared, tx });
        }
    };
    let metaint = resp
        .header("icy-metaint")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n > 0);
    let mime = resp.content_type().to_ascii_lowercase();
    *shared.info.lock().unwrap() = Info {
        mime: mime.clone(),
        bitrate: resp
            .header("icy-br")
            .and_then(|v| v.split(',').next()?.trim().parse().ok()),
        codec: None,
    };
    shared.connected.store(true, Ordering::Relaxed);
    let tx = spawn_decoder(shared, mime);
    pump(resp.into_reader(), metaint, &Feed { shared, tx }, false)
}

/// Start the decoder thread, returning where to send it the stream.
fn spawn_decoder(shared: &Arc<Shared>, mime: String) -> SyncSender<Vec<u8>> {
    // A few chunks of slack; the decoder keeps up easily.
    let (tx, rx) = sync_channel(16);
    let s = shared.clone();
    thread::spawn(move || {
        decode(rx, &mime, &s);
        s.decoder_done.store(true, Ordering::Relaxed);
    });
    tx
}

/// The network side's way to the recorder and the decoder.
pub(super) struct Feed<'a> {
    shared: &'a Shared,
    tx: SyncSender<Vec<u8>>,
}

impl Feed<'_> {
    /// Hand on a piece of the stream. False once there's no one to hand
    /// it to: we were told to stop, or the decoder gave up (it said why).
    pub(super) fn send(&self, bytes: &[u8]) -> bool {
        if self.stopped() {
            return false;
        }
        if let Some(rec) = self.shared.recorder.lock().unwrap().as_mut()
            && let Err(e) = rec.feed(bytes)
        {
            *self.shared.record_error.lock().unwrap() = Some(e);
        }
        self.tx.send(bytes.to_vec()).is_ok()
    }

    pub(super) fn stopped(&self) -> bool {
        self.shared.stopped()
    }

    /// A song title, or None for an empty one.
    pub(super) fn set_title(&self, title: Option<String>) {
        *self.shared.title.lock().unwrap() = title;
    }

    pub(super) fn set_bitrate(&self, kbps: Option<u32>) {
        self.shared.info.lock().unwrap().bitrate = kbps;
    }

    /// Prepended to the codec the decoder finds ("HLS · HE-AAC").
    pub(super) fn set_transport(&self, name: &str) {
        *self.shared.transport.lock().unwrap() = Some(name.to_string());
    }
}

/// Copy the stream to the recorder and the decoder until it ends or
/// we're told to stop. A station ending is an error; a song (`finite`)
/// ending is just its end.
fn pump(
    reader: impl Read,
    metaint: Option<usize>,
    feed: &Feed,
    finite: bool,
) -> Result<(), String> {
    let mut reader = IcyReader::new(reader, metaint);
    let mut buf = vec![0; 16 * 1024];
    while !feed.stopped() {
        let n = reader
            .read(&mut buf)
            .map_err(|e| t!("Connection lost: {e}", e = e))?;
        if n == 0 && finite {
            return Ok(());
        }
        if n == 0 {
            return Err(t!("The station stopped sending").into());
        }
        if let Some(t) = reader.new_title.take() {
            feed.set_title(t);
        }
        if !feed.send(&buf[..n]) {
            return Ok(());
        }
    }
    Ok(())
}

/// The HTTP client for a station, also for an HLS station's pieces.
pub(super) fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        // A live stream never finishes, so no overall timeout: just give up
        // when it goes quiet.
        .timeout_read(Duration::from_secs(15))
        // Some stations (SomaFM) turn away clients that don't say who they are.
        .user_agent(concat!("tuinamp/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// What a station's link led to.
enum Opened {
    /// The audio itself.
    Stream(Box<ureq::Response>),
    /// An HLS playlist: its text, and its address after redirects (what
    /// the addresses in it are relative to).
    Hls { url: String, playlist: String },
}

/// GET the stream. Station links are sometimes playlists (`.m3u`, `.pls`)
/// that point at the real stream; follow those, a few levels at most. An
/// HLS playlist (`.m3u8` with `#EXT-X-` lines) is the station itself.
fn open(agent: &ureq::Agent, url: &str) -> Result<Opened, String> {
    let mut url = url.to_string();
    for _ in 0..3 {
        let resp = agent
            .get(&url)
            // "Send me the song titles too."
            .set("Icy-MetaData", "1")
            .call()
            .map_err(|e| match e {
                ureq::Error::Status(code, r) => {
                    t!("The station answered {code} {text}", code = code, text = r.status_text())
                }
                ureq::Error::Transport(t) => t!("Can't connect: {t}", t = t),
            })?;
        let mime = resp.content_type().to_ascii_lowercase();
        let path = url
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let playlist = mime.contains("mpegurl")
            || mime.contains("scpls")
            || mime.contains("x-pls")
            || path.ends_with(".m3u")
            || path.ends_with(".m3u8")
            || path.ends_with(".pls");
        if !playlist {
            return Ok(Opened::Stream(Box::new(resp)));
        }
        let base = resp.get_url().to_string();
        let mut text = String::new();
        resp.into_reader()
            .take(PLAYLIST_MAX_BYTES)
            .read_to_string(&mut text)
            .map_err(|e| t!("Can't read the playlist: {e}", e = e))?;
        if text.contains("#EXT-X-") {
            return Ok(Opened::Hls {
                url: base,
                playlist: text,
            });
        }
        let next = first_stream_in_playlist(&text).ok_or(t!("The playlist has no stream in it"))?;
        url = hls::join(&base, &next);
    }
    Err(t!("Too many playlists pointing at playlists").into())
}

/// GET with the agent, as one error message.
pub(super) fn get(agent: &ureq::Agent, url: &str) -> Result<ureq::Response, String> {
    agent.get(url).call().map_err(|e| match e {
        ureq::Error::Status(code, r) => {
            t!("The station answered {code} {text}", code = code, text = r.status_text())
        }
        ureq::Error::Transport(t) => t!("Can't connect: {t}", t = t),
    })
}

/// The first web address in an M3U (one per line) or PLS (`File1=...`).
fn first_stream_in_playlist(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .map(|l| match l.split_once('=') {
            Some((k, v)) if k.to_ascii_lowercase().starts_with("file") => v.trim(),
            _ => l,
        })
        .find(|l| super::valid_url(l))
        .map(String::from)
}

/// Takes the ICY metadata out of a stream. With `icy-metaint: N`, after
/// every N bytes of audio comes one length byte L, then L×16 bytes of text
/// like `StreamTitle='Artist - Song';`.
struct IcyReader<R> {
    inner: R,
    metaint: Option<usize>,
    /// Audio bytes left before the next metadata block.
    left: usize,
    /// Set when a block brought a title: Some(None) means it was empty.
    new_title: Option<Option<String>>,
}

impl<R: Read> IcyReader<R> {
    fn new(inner: R, metaint: Option<usize>) -> Self {
        Self {
            inner,
            metaint,
            left: metaint.unwrap_or(0),
            new_title: None,
        }
    }
}

impl<R: Read> Read for IcyReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(metaint) = self.metaint else {
            return self.inner.read(buf);
        };
        if self.left == 0 {
            let mut len = [0u8];
            if self.inner.read(&mut len)? == 0 {
                return Ok(0);
            }
            let mut meta = vec![0; len[0] as usize * 16];
            self.inner.read_exact(&mut meta)?;
            if let Some(t) = stream_title(&meta) {
                self.new_title = Some(t);
            }
            self.left = metaint;
        }
        let want = buf.len().min(self.left);
        let n = self.inner.read(&mut buf[..want])?;
        self.left -= n;
        Ok(n)
    }
}

/// `StreamTitle='…';` out of a metadata block. Some(None) for an empty
/// title, None if the block doesn't have one at all.
fn stream_title(meta: &[u8]) -> Option<Option<String>> {
    // Mostly UTF-8, but older stations send Latin-1, where every byte is
    // the character with that number.
    let text = match std::str::from_utf8(meta) {
        Ok(s) => s.to_string(),
        Err(_) => meta.iter().map(|&b| b as char).collect(),
    };
    let text = text.trim_end_matches('\0');
    let start = text.find("StreamTitle='")? + "StreamTitle='".len();
    let rest = &text[start..];
    let end = rest
        .find("';")
        .or_else(|| rest.rfind('\''))
        .unwrap_or(rest.len());
    let title = rest[..end].trim();
    Some((!title.is_empty()).then(|| title.to_string()))
}

// ───────────────────────────── decoding ─────────────────────────────

/// Decode chunks from the network thread into the queue.
fn decode(rx: Receiver<Vec<u8>>, mime: &str, shared: &Shared) {
    let mut pipe = Pipe {
        rx: Mutex::new(rx),
        chunk: Vec::new(),
        pos: 0,
        consumed: shared.consumed.clone(),
    };
    let mut sink = Sink::new(shared);
    let done = match sniff(mime, pipe.peek(SNIFF_BYTES)) {
        Format::Adts => aac::decode(&mut pipe, &mut sink),
        Format::OggOpus => opus::decode(&mut pipe, &mut sink),
        Format::Other => {
            if let Some(name) = other_name(mime, pipe.peek(SNIFF_BYTES)) {
                sink.set_codec(name);
            }
            decode_other(pipe, mime, &mut sink)
        }
    };
    match done {
        Ok(()) => sink.finish(),
        Err(e) => shared.fail(e),
    }
}

enum Format {
    /// AAC in ADTS frames: what AAC stations and most HLS stations send.
    Adts,
    OggOpus,
    /// MP3, Ogg Vorbis, FLAC... for the files' decoder.
    Other,
}

/// Which decoder, from the first bytes and the Content-Type.
fn sniff(mime: &str, head: &[u8]) -> Format {
    if head.starts_with(b"OggS") {
        // The first page holds just the codec's header packet.
        let first = &head[..head.len().min(128)];
        if first.windows(8).any(|w| w == b"OpusHead") {
            return Format::OggOpus;
        }
        return Format::Other;
    }
    // Only where the station doesn't say it's something else: in 4 KB of
    // MP3 or MP4, two bytes that look like a frame header can turn up.
    let other = ["mpeg", "mp3", "mp4", "m4a", "ogg", "flac", "vorbis", "opus", "wav"]
        .iter()
        .any(|m| mime.contains(m));
    if !other && aac::adts_start(head, mime.contains("aac")).is_some() {
        return Format::Adts;
    }
    Format::Other
}

/// What the files' decoder will play, when it's clear from the start:
/// an Ogg stream's first packet names its codec.
fn other_name(mime: &str, head: &[u8]) -> Option<&'static str> {
    let first = &head[..head.len().min(128)];
    let has = |name: &[u8]| first.windows(name.len()).any(|w| w == name);
    if head.starts_with(b"OggS") {
        return if has(b"\x01vorbis") {
            Some("Vorbis")
        } else if has(b"\x7fFLAC") {
            Some("FLAC")
        } else {
            None
        };
    }
    if head.starts_with(b"fLaC") {
        return Some("FLAC");
    }
    (mime.contains("mpeg") || mime.contains("mp3")).then_some("MP3")
}

/// The files' decoder (rodio's, symphonia underneath).
fn decode_other(pipe: Pipe, mime: &str, sink: &mut Sink) -> Result<(), String> {
    let mut builder = Decoder::builder().with_data(pipe).with_seekable(false);
    if !mime.is_empty() {
        builder = builder.with_mime_type(mime);
    }
    let decoder = builder.build().map_err(|e| {
        let what = if mime.is_empty() { t!("this stream") } else { mime };
        t!("Can't play {what}: {e}", what = what, e = e)
    })?;
    let (channels, rate) = (decoder.channels().get(), decoder.sample_rate().get());
    let mut batch = Vec::with_capacity(BATCH);
    for s in decoder {
        batch.push(s);
        if batch.len() == BATCH {
            if !sink.push(channels, rate, &batch)? {
                return Ok(());
            }
            batch.clear();
        }
    }
    sink.push(channels, rate, &batch)?;
    Ok(())
}

/// Where the decoders put what they make: the queue, at most
/// `QUEUE_MAX_SECS` ahead of the speakers.
pub(super) struct Sink<'a> {
    shared: &'a Shared,
    batch: Vec<Sample>,
    /// Channels and rate of the first samples; the queue stays in them.
    format: Option<(u16, u32)>,
    max: usize,
}

impl<'a> Sink<'a> {
    fn new(shared: &'a Shared) -> Self {
        Self {
            shared,
            batch: Vec::with_capacity(2 * BATCH),
            format: None,
            max: 0,
        }
    }

    /// Interleaved samples, `channels` by `rate`. False once we're told to
    /// stop. The first call sets the format; after it, a different number
    /// of channels is mixed to it (an Ogg station's next song in mono),
    /// but a different rate can't be played.
    pub(super) fn push(&mut self, channels: u16, rate: u32, samples: &[Sample]) -> Result<bool, String> {
        if channels == 0 || rate == 0 {
            return Err(t!("Can't play {what}: {e}", what = t!("this stream"), e = "no channels"));
        }
        let (ch, r) = *self.format.get_or_insert_with(|| {
            let format = (
                ChannelCount::new(channels).unwrap(),
                SampleRate::new(rate).unwrap(),
            );
            *self.shared.format.lock().unwrap() = Some(format);
            self.max = (channels as u32 * rate * QUEUE_MAX_SECS) as usize;
            (channels, rate)
        });
        if rate != r {
            return Err(t!("The station changed its sample rate").into());
        }
        if channels == ch {
            self.batch.extend_from_slice(samples);
        } else {
            for frame in samples.chunks_exact(channels as usize) {
                for c in 0..ch as usize {
                    // Mono to all; else channel by channel, the rest dropped.
                    self.batch.push(frame[c.min(frame.len() - 1)]);
                }
            }
        }
        if self.batch.len() < BATCH {
            return Ok(!self.shared.stopped());
        }
        Ok(self.flush())
    }

    /// Move the batch to the queue, waiting while it's full. False once
    /// we're told to stop.
    fn flush(&mut self) -> bool {
        while self.shared.queue.lock().unwrap().len() > self.max {
            if self.shared.stopped() {
                return false;
            }
            thread::sleep(Duration::from_millis(50));
        }
        self.shared
            .decoded
            .fetch_add(self.batch.len() as u64, Ordering::Relaxed);
        self.shared.queue.lock().unwrap().extend(self.batch.drain(..));
        !self.shared.stopped()
    }

    fn finish(mut self) {
        self.flush();
    }

    pub(super) fn set_codec(&self, name: &str) {
        *self.shared.codec.lock().unwrap() = Some(name.to_string());
    }

    /// A song title from inside the stream (an Ogg station's tags).
    pub(super) fn set_title(&self, title: Option<String>) {
        *self.shared.title.lock().unwrap() = title;
    }
}

/// The decoder wants a file; this reads the chunks the network thread
/// sends as one. It can't seek, and says so.
struct Pipe {
    // The decoder needs `Sync`, which a Receiver isn't on its own. Only
    // this thread ever touches it, so `get_mut` never actually locks.
    rx: Mutex<Receiver<Vec<u8>>>,
    chunk: Vec<u8>,
    pos: usize,
    /// Counts the bytes handed to the decoder.
    consumed: Arc<AtomicU64>,
}

impl Pipe {
    /// Up to `n` bytes of what comes next, without taking them (fewer if
    /// the stream ends first).
    fn peek(&mut self, n: usize) -> &[u8] {
        while self.chunk.len() - self.pos < n {
            match self.rx.get_mut().unwrap().recv() {
                Ok(c) => {
                    self.chunk.drain(..self.pos);
                    self.pos = 0;
                    self.chunk.extend(c);
                }
                Err(_) => break,
            }
        }
        &self.chunk[self.pos..]
    }
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.pos >= self.chunk.len() {
            match self.rx.get_mut().unwrap().recv() {
                Ok(c) => {
                    self.chunk = c;
                    self.pos = 0;
                }
                Err(_) => return Ok(0), // network thread done: end of stream
            }
        }
        // Small reads: the decoder buffers whatever one read gives it, up to
        // 32 KB, and bytes sitting there would throw `audible_byte` off by
        // seconds on a slow station.
        let n = buf
            .len()
            .min(self.chunk.len() - self.pos)
            .min(PIPE_READ_MAX);
        buf[..n].copy_from_slice(&self.chunk[self.pos..self.pos + n]);
        self.pos += n;
        self.consumed.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl Seek for Pipe {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a live stream can't seek",
        ))
    }
}

// ───────────────────────────── playing ─────────────────────────────

/// The station as a rodio `Source`: whatever the decoder has queued.
pub struct LiveSource {
    shared: Arc<Shared>,
    channels: ChannelCount,
    rate: SampleRate,
    /// Samples taken from the queue, a whole number of frames, so a gap
    /// of silence never swaps left and right.
    frame: Vec<Sample>,
    next: usize,
    buffering: bool,
    /// Samples left in the current span, see `current_span_len`.
    span_left: usize,
}

/// Samples per span (rounded to whole frames, see `LiveSource::span`).
const SPAN: usize = 4096;

impl LiveSource {
    /// A span's length for this many channels: `SPAN`, in whole frames.
    fn span(&self) -> usize {
        let ch = self.channels.get() as usize;
        SPAN.div_ceil(ch) * ch
    }

    fn refill(&mut self) {
        self.frame.clear();
        self.next = 0;
        let ch = self.channels.get() as usize;
        let per_sec = ch as f32 * self.rate.get() as f32;
        let done = self.shared.decoder_done.load(Ordering::Relaxed);
        let mut q = self.shared.queue.lock().unwrap();
        if self.buffering && (q.len() as f32 >= per_sec * REBUFFER_SECS || done) {
            self.buffering = false;
            self.shared.buffering.store(false, Ordering::Relaxed);
        } else if !self.buffering && q.is_empty() && !done {
            self.buffering = true;
            self.shared.buffering.store(true, Ordering::Relaxed);
        }
        if !self.buffering {
            let n = q.len().min(2048) / ch * ch;
            self.frame.extend(q.drain(..n));
        }
    }
}

impl Iterator for LiveSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.next >= self.frame.len() {
            if self.shared.stop.load(Ordering::Relaxed) {
                return None;
            }
            self.refill();
            if self.frame.is_empty() {
                if self.shared.decoder_done.load(Ordering::Relaxed)
                    && self.shared.queue.lock().unwrap().is_empty()
                {
                    return None; // the station is gone and we've played it all
                }
                // One frame of silence while waiting.
                self.frame.resize(self.channels.get() as usize, 0.0);
            }
        }
        let s = self.frame[self.next];
        self.next += 1;
        self.span_left -= 1;
        if self.span_left == 0 {
            self.span_left = self.span();
        }
        Some(s)
    }
}

impl Source for LiveSource {
    /// Never `None` ("one endless span"), even though a station never
    /// ends: rodio only re-reads the sample rate and channels at the start
    /// of a span, so after an endless one it would play the next station at
    /// this one's rate (a 44.1 kHz station after a 22 kHz one: slow).
    fn current_span_len(&self) -> Option<usize> {
        Some(self.span_left)
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
        Err(SeekError::NotSupported {
            underlying_source: "a live radio stream",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icy_metadata_is_taken_out() {
        // 4 audio bytes, a 1×16-byte block with a title, 4 more, an empty block.
        let mut data = b"abcd".to_vec();
        let mut meta = b"StreamTitle='A - B';".to_vec();
        meta.resize(32, 0);
        data.push(2);
        data.extend(&meta);
        data.extend(b"efgh");
        data.push(0);
        data.extend(b"ij");
        let mut r = IcyReader::new(&data[..], Some(4));
        let mut audio: Vec<u8> = Vec::new();
        let mut buf = [0u8; 3];
        let mut titles = Vec::new();
        loop {
            let n = r.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            audio.extend(&buf[..n]);
            if let Some(t) = r.new_title.take() {
                titles.push(t);
            }
        }
        assert_eq!(audio, b"abcdefghij");
        assert_eq!(titles, vec![Some("A - B".to_string())]);
    }

    #[test]
    fn titles() {
        assert_eq!(stream_title(b"StreamTitle='';StreamUrl='';"), Some(None));
        assert_eq!(stream_title(b"StreamUrl='x';"), None);
        assert_eq!(
            stream_title(b"StreamTitle='It's me';"),
            Some(Some("It's me".into()))
        );
        // Latin-1 "Canción".
        assert_eq!(
            stream_title(b"StreamTitle='Canci\xf3n';"),
            Some(Some("Canción".into()))
        );
    }

    #[test]
    fn sniffs_the_decoder() {
        let mut adts = rusty_aac::write_adts_header(&rusty_aac::AdtsHeader {
            object_type: 2,
            sample_rate: 44100,
            channels: 2,
            frame_length: 300,
            header_len: 7,
        })
        .to_vec();
        adts.resize(300, 0);
        let two = [adts.clone(), adts].concat();
        assert!(matches!(sniff("audio/aacp", &two), Format::Adts));
        assert!(matches!(sniff("", &two), Format::Adts));
        assert!(matches!(sniff("audio/mp4", &two), Format::Other));
        let mut ogg = b"OggS\0\x02".to_vec();
        ogg.resize(28, 0);
        assert!(matches!(sniff("audio/ogg", &[&ogg[..], b"OpusHead"].concat()), Format::OggOpus));
        assert!(matches!(sniff("audio/ogg", &[&ogg[..], b"\x01vorbis"].concat()), Format::Other));
        assert_eq!(other_name("audio/ogg", &[&ogg[..], b"\x01vorbis"].concat()), Some("Vorbis"));
        assert_eq!(other_name("application/ogg", &[&ogg[..], b"\x7fFLAC"].concat()), Some("FLAC"));
        assert_eq!(other_name("audio/mpeg", &[0xFF, 0xFB]), Some("MP3"));
        assert_eq!(other_name("audio/mp4", b"....ftyp"), None);
    }

    #[test]
    fn playlists() {
        let pls = "[playlist]\nNumberOfEntries=1\nFile1=http://a.example/live\nTitle1=A\n";
        assert_eq!(
            first_stream_in_playlist(pls).as_deref(),
            Some("http://a.example/live")
        );
        let m3u = "#EXTM3U\n#EXTINF:-1,B\nhttps://b.example/s.mp3\n";
        assert_eq!(
            first_stream_in_playlist(m3u).as_deref(),
            Some("https://b.example/s.mp3")
        );
        assert_eq!(first_stream_in_playlist("nothing"), None);
    }
}
