//! Audio output: a thin wrapper around `rodio`.
//!
//! rodio does the hard parts. Symphonia (a pure-Rust decoder) turns
//! FLAC/MP3/AAC/Vorbis/WAV/... into samples, and `cpal` hands them to the
//! sound system (PipeWire/PulseAudio/ALSA on Linux). On Android (Termux)
//! we talk to AAudio ourselves instead, see `android`. Playback runs on
//! rodio's own audio thread, so the UI never has to feed it: we just say
//! "load this file", "pause", "seek", and read the position back.
//!
//! This module only knows about one file (or radio stream, see
//! `radio::stream`) at a time. Which file comes next
//! (the playlist, repeat, play counts) is decided in `App` (`app/playback.rs`).
//!
//! Fades happen here too: every source passes through a gain that ramps
//! sample by sample on the audio thread (see `Gain`), so a fade is smooth
//! however seldom the UI looks. A player that's fading out (stop, or the
//! old track of a crossfade) is set aside in `outgoing` while a fresh one
//! takes over, and dropped once its fade is done.
//!
//! Files (and online songs) go through `Stretch` first, which plays them
//! faster or slower without changing the pitch; live radio doesn't.
//!
//! Everything (radio too) then goes through the equalizer (`eq`), which
//! passes samples straight through while it's off.
//!
//! It also *taps* the audio for the spectrum analyzer: each file's samples
//! pass through `Tap` on their way to the speakers, which keeps a copy of
//! the newest ones for the UI thread to read.

use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::File,
    io::{BufReader, Cursor, Read, Seek},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

#[cfg(not(target_os = "android"))]
use rodio::{DeviceSinkBuilder, MixerDeviceSink};
use rodio::{
    ChannelCount, Decoder, Player, Sample, SampleRate, Source, mixer::Mixer, source::SeekError,
};

use crate::{
    audio::eq::{self, Equalize},
    audio::spectrum::FFT_SIZE,
    audio::stretch::{Position, Speed, Stretch},
};

pub struct Audio {
    // Rust drops fields top to bottom, so the players go before the
    // device they're connected to.
    // A RefCell, so all of this works through `&self`.
    state: RefCell<State>,
    mixer: Mixer,
    _device: Output,
    tapped: Arc<Tapped>,
    /// Playback speed, for every file loaded.
    speed: Arc<Speed>,
    /// The equalizer's curve, for everything loaded.
    eq: Arc<eq::Params>,
}

struct State {
    /// What's playing (or paused, or loaded).
    player: Player,
    /// The fade of `player`'s source.
    gain: Arc<Gain>,
    /// Players fading out, each dropped at its time.
    outgoing: Vec<(Player, Instant)>,
    /// A fading pause: really pause at this time.
    pause_at: Option<Instant>,
    /// Seconds the next loaded file fades in over (a crossfade).
    fade_in: Option<f32>,
    /// Player volume (already squared), for new players too.
    volume: f32,
    /// How far into the loaded file playback is, in its own time (with a
    /// speed other than 1×, rodio's own count is in real time). None for
    /// live radio, which uses rodio's.
    position: Option<Arc<Position>>,
}

impl State {
    /// Set the playing player aside to fade out over `secs`, and put a
    /// fresh (paused) one in its place.
    fn retire(&mut self, mixer: &Mixer, secs: f32) {
        let fresh = Player::connect_new(mixer);
        fresh.pause();
        fresh.set_volume(self.volume);
        let old = std::mem::replace(&mut self.player, fresh);
        self.position = None;
        self.gain.fade_to(0.0, secs);
        // Only the new one feeds the spectrum.
        self.gain.tap.store(false, Ordering::Relaxed);
        self.gain = Arc::new(Gain::new(1.0));
        self.pause_at = None;
        self.outgoing.push((old, Instant::now() + Duration::from_secs_f32(secs)));
    }

    /// Wrap `source` in a tap and make it the only thing queued, paused.
    fn replace<S: Source + Send + 'static>(
        &mut self,
        source: S,
        tapped: &Arc<Tapped>,
        eq: &Arc<eq::Params>,
        fade_in: Option<f32>,
    ) {
        // Empty the queue (this also pauses and resets the position to 0).
        self.player.clear();
        tapped.clear();
        self.pause_at = None;
        self.gain = Arc::new(Gain::new(1.0));
        // Fading in: from silence, at the speed that takes `secs`.
        let start = match fade_in {
            Some(secs) => {
                self.gain.fade_to(1.0, secs);
                0.0
            }
            None => 1.0,
        };
        let source = Equalize::new(source, eq.clone());
        self.player.append(Tap::new(source, tapped.clone(), self.gain.clone(), start));
    }
}

#[cfg(not(target_os = "android"))]
type Output = MixerDeviceSink;
#[cfg(target_os = "android")]
type Output = android::Output;

/// Open the system's default sound output, returning it and the mixer
/// that feeds it.
#[cfg(not(target_os = "android"))]
fn open_output() -> Result<(Output, Mixer), String> {
    let mut device = DeviceSinkBuilder::from_default_device()
        .map_err(|e| e.to_string())?
        // rodio prints stream errors to stderr by default, which would
        // scribble over the TUI. Ignore them instead.
        .with_error_callback(|_| {})
        .open_sink_or_fallback()
        .map_err(|e| e.to_string())?;
    // Same for the "dropping DeviceSink" note printed on quit.
    device.log_on_drop(false);
    let mixer = device.mixer().clone();
    Ok((device, mixer))
}

#[cfg(target_os = "android")]
use android::open as open_output;

impl Audio {
    /// Open the system's default sound output.
    pub fn new() -> Result<Self, String> {
        let (device, mixer) = open_output()?;
        let player = Player::connect_new(&mixer);
        player.pause();
        Ok(Self {
            state: RefCell::new(State {
                player,
                gain: Arc::new(Gain::new(1.0)),
                outgoing: Vec::new(),
                pause_at: None,
                fade_in: None,
                volume: 1.0,
                position: None,
            }),
            mixer,
            _device: device,
            tapped: Arc::default(),
            speed: Arc::new(Speed::new()),
            eq: Arc::new(eq::Params::new()),
        })
    }

    /// Call often (every frame): finishes fading pauses, and drops
    /// players that are done fading out.
    pub fn tick(&self) {
        let mut st = self.state.borrow_mut();
        let now = Instant::now();
        if st.pause_at.is_some_and(|t| now >= t) {
            st.pause_at = None;
            st.player.pause();
        }
        st.outgoing.retain(|(p, at)| now < *at && !p.empty());
    }

    /// Replace whatever is loaded with `path`, paused at the start.
    /// Fails if the file can't be opened or its format can't be decoded.
    pub fn load(&self, path: &Path) -> Result<(), String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        let ext = path.extension().and_then(|e| e.to_str());
        // Files up to IN_MEMORY_MAX are read whole now, so the disk can
        // go to sleep while they play: a spun-down hard disk takes many
        // seconds to wake, longer than the audio buffer lasts. Bigger
        // ones (a whole album in one file) are read as they play.
        if len <= IN_MEMORY_MAX {
            let mut bytes = Vec::with_capacity(len as usize);
            file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            let len = bytes.len() as u64;
            self.load_decoder(Cursor::new(bytes), len, ext)
        } else {
            self.load_decoder(BufReader::new(file), len, ext)
        }
    }

    fn load_decoder<R>(&self, data: R, len: u64, ext: Option<&str>) -> Result<(), String>
    where
        R: Read + Seek + Send + Sync + 'static,
    {
        let mut builder = Decoder::builder()
            .with_data(data)
            // Knowing the size and that we can jump around in the file
            // makes seeking work (and fast).
            .with_byte_len(len)
            .with_seekable(true);
        // The extension tells the decoder what to expect, saving it
        // from guessing.
        if let Some(ext) = ext {
            builder = builder.with_hint(ext);
        }
        let decoder = builder.build().map_err(|e| e.to_string())?;
        let fade_in = self.state.borrow_mut().fade_in.take();
        self.load_stretched(decoder, fade_in);
        Ok(())
    }

    /// Replace whatever is loaded with a song still downloading (YouTube),
    /// paused. Unlike the radio, it plays at the speed set.
    pub fn load_song<S: Source + Send + 'static>(&self, source: S) {
        let fade_in = self.state.borrow_mut().fade_in.take();
        self.load_stretched(source, fade_in);
    }

    fn load_stretched<S: Source + Send + 'static>(&self, source: S, fade_in: Option<f32>) {
        let position = Arc::new(Position::default());
        let mut st = self.state.borrow_mut();
        st.replace(Stretch::new(source, self.speed.clone(), position.clone()), &self.tapped, &self.eq, fade_in);
        st.position = Some(position);
    }

    /// Replace whatever is loaded with a live stream (radio), paused. It
    /// always plays at 1×.
    pub fn load_live<S: Source + Send + 'static>(&self, source: S) {
        let mut st = self.state.borrow_mut();
        st.fade_in = None;
        st.replace(source, &self.tapped, &self.eq, None);
        st.position = None;
    }

    /// Play files faster or slower (1.0: as they are), keeping the pitch.
    /// Takes effect at once, also on what's playing.
    pub fn set_speed(&self, speed: f32) {
        self.speed.set(speed);
    }

    /// The equalizer: on or off, and its curve. Takes effect within a few
    /// milliseconds, also on what's playing.
    pub fn set_eq(&self, on: bool, curve: &eq::Curve) {
        self.eq.set(on, curve);
    }

    /// Play (or resume) right away at full volume: no fade in, and a
    /// fading pause that's still going is called off.
    pub fn play(&self) {
        let mut st = self.state.borrow_mut();
        st.pause_at = None;
        st.gain.fade_to(1.0, 0.0);
        st.player.play();
    }

    /// Pause, fading out over `fade` seconds first (0: at once).
    pub fn pause(&self, fade: f32) {
        let mut st = self.state.borrow_mut();
        if fade <= 0.0 || st.player.is_paused() || st.player.empty() {
            st.pause_at = None;
            st.player.pause();
            return;
        }
        if st.pause_at.is_none() {
            st.gain.fade_to(0.0, fade);
            st.pause_at = Some(Instant::now() + Duration::from_secs_f32(fade));
        }
    }

    /// Unload the file, fading it out over `fade` seconds (0: at once).
    /// Something else can be loaded and play meanwhile.
    pub fn stop(&self, fade: f32) {
        let mut st = self.state.borrow_mut();
        st.fade_in = None;
        let audible = !st.player.is_paused() && !st.player.empty();
        if fade > 0.0 && audible {
            // A fading pause that's under way: finish over what's left of it.
            let fade = st
                .pause_at
                .map_or(fade, |t| t.saturating_duration_since(Instant::now()).as_secs_f32());
            st.retire(&self.mixer, fade);
        } else {
            st.pause_at = None;
            st.player.clear();
        }
        self.tapped.clear();
    }

    /// Start a crossfade: what's playing fades out over `out` seconds
    /// (keeping on playing meanwhile), and the next file `load`ed fades in
    /// over `fade_in` seconds.
    pub fn crossfade(&self, out: f32, fade_in: f32) {
        let mut st = self.state.borrow_mut();
        st.retire(&self.mixer, out);
        st.fade_in = Some(fade_in);
    }

    /// Copy the newest mono samples into `out` (replacing what's there)
    /// and return their sample rate. Used by the spectrum analyzer.
    pub fn recent_samples(&self, out: &mut Vec<f32>) -> u32 {
        out.clear();
        out.extend(self.tapped.samples.lock().unwrap().iter());
        self.tapped.sample_rate.load(Ordering::Relaxed)
    }

    /// Jump to `secs` into the track.
    pub fn seek(&self, secs: f64) -> Result<(), String> {
        self.state
            .borrow()
            .player
            .try_seek(Duration::from_secs_f64(secs.max(0.0)))
            .map_err(|e| e.to_string())
    }

    /// `percent` from 0 to 100. Squared, because hearing isn't linear:
    /// with a straight line, the bottom half of the slider would be
    /// almost all of the useful range.
    /// A short sound on top of what plays, at the volume set: its own
    /// player on the same mixer, dropped once it's done (see `tick`).
    pub fn effect(&self, bytes: &'static [u8]) {
        let decoder = Decoder::builder()
            .with_data(Cursor::new(bytes))
            .with_byte_len(bytes.len() as u64)
            .with_seekable(true)
            .with_hint("mp3")
            .build();
        let Ok(source) = decoder else { return };
        let player = Player::connect_new(&self.mixer);
        let mut st = self.state.borrow_mut();
        player.set_volume(st.volume);
        player.append(source);
        st.outgoing.push((player, Instant::now() + Duration::from_secs(5)));
    }

    pub fn set_volume(&self, percent: u16) {
        let v = percent.min(100) as f32 / 100.0;
        let mut st = self.state.borrow_mut();
        st.volume = v * v;
        st.player.set_volume(v * v);
        for (p, _) in &st.outgoing {
            p.set_volume(v * v);
        }
    }

    /// Seconds into the loaded track.
    pub fn position(&self) -> f64 {
        let st = self.state.borrow();
        match &st.position {
            Some(p) => p.get(),
            None => st.player.get_pos().as_secs_f64(),
        }
    }

    /// True once the loaded track has played to the end (or nothing is
    /// loaded).
    pub fn finished(&self) -> bool {
        self.state.borrow().player.empty()
    }
}

// ─────────────────────────────── fades ───────────────────────────────

/// A source's gain, set from the UI thread and ramped on the audio
/// thread. f32s are stored as their bits, since there's no atomic f32.
struct Gain {
    /// Where the gain is heading, 0 to 1.
    target: AtomicU32,
    /// How fast it gets there: gain per second (infinite: at once).
    speed: AtomicU32,
    /// Whether this source feeds the spectrum analyzer.
    tap: AtomicBool,
}

impl Gain {
    fn new(target: f32) -> Self {
        Self {
            target: AtomicU32::new(target.to_bits()),
            speed: AtomicU32::new(f32::INFINITY.to_bits()),
            tap: AtomicBool::new(true),
        }
    }

    /// Go to `target` within `secs` (a full 0 to 1 sweep takes `secs`).
    fn fade_to(&self, target: f32, secs: f32) {
        let speed = if secs > 0.0 { 1.0 / secs } else { f32::INFINITY };
        self.speed.store(speed.to_bits(), Ordering::Relaxed);
        self.target.store(target.to_bits(), Ordering::Relaxed);
    }
}

// ─────────────────────────── the sample tap ───────────────────────────

/// Samples shared between the audio thread (writes) and the UI (reads).
#[derive(Default)]
struct Tapped {
    /// The newest `FFT_SIZE` samples, mixed down to mono. A `VecDeque` is
    /// a ring buffer: pushing at the back and dropping from the front are
    /// both cheap.
    samples: Mutex<VecDeque<f32>>,
    /// An atomic is a number two threads can share without a lock.
    sample_rate: AtomicU32,
}

impl Tapped {
    fn clear(&self) {
        self.samples.lock().unwrap().clear();
    }
}

/// Wraps a `Source` (here, the decoder) and passes every sample through,
/// times its fade's gain, keeping a mono copy in `Tapped`.
///
/// rodio's audio thread calls `next()` about 88,000 times a second (44.1 kHz
/// stereo) and must never wait, or you'd hear clicks. So samples are
/// collected in `pending` and handed over in batches, with `try_lock`: if
/// the UI happens to be reading at that moment, we keep them for the next
/// batch instead of blocking.
struct Tap<S> {
    inner: S,
    tapped: Arc<Tapped>,
    pending: Vec<f32>,
    /// Mixing channels into one: running sum and position within a frame
    /// (a frame is one sample per channel: left, right).
    frame_sum: f32,
    frame_pos: u16,
    channels: u16,
    fade: Arc<Gain>,
    /// The gain now, and how much it moves per frame towards its target.
    gain: f32,
    target: f32,
    per_frame: f32,
    tapping: bool,
    frames: u32,
}

/// Samples per hand-over: ~6 ms at 44.1 kHz, small next to a 50 ms frame.
const BATCH: usize = 256;

/// The biggest file `Audio::load` reads whole into memory (compressed, as
/// it is on disk): a long FLAC song fits, an hour-long album in one file
/// doesn't.
const IN_MEMORY_MAX: u64 = 100 * 1024 * 1024;

impl<S: Source> Tap<S> {
    fn new(inner: S, tapped: Arc<Tapped>, fade: Arc<Gain>, gain: f32) -> Self {
        tapped
            .sample_rate
            .store(inner.sample_rate().get(), Ordering::Relaxed);
        Self {
            fade,
            gain,
            target: gain,
            per_frame: f32::INFINITY,
            tapping: true,
            frames: 0,
            channels: inner.channels().get(),
            inner,
            tapped,
            pending: Vec::with_capacity(BATCH),
            frame_sum: 0.0,
            frame_pos: 0,
        }
    }

    /// Move the gain one frame's worth towards its target. The atomics are
    /// re-read every 64 frames: often enough (~1.5 ms), and cheap.
    fn next_frame_gain(&mut self) {
        self.frames = self.frames.wrapping_add(1);
        if self.frames % 64 == 1 {
            let target = f32::from_bits(self.fade.target.load(Ordering::Relaxed));
            let speed = f32::from_bits(self.fade.speed.load(Ordering::Relaxed));
            self.target = target;
            self.per_frame = speed / self.inner.sample_rate().get() as f32;
            self.tapping = self.fade.tap.load(Ordering::Relaxed);
        }
        if self.gain < self.target {
            self.gain = (self.gain + self.per_frame).min(self.target);
        } else if self.gain > self.target {
            self.gain = (self.gain - self.per_frame).max(self.target);
        }
    }

    fn hand_over(&mut self) {
        if let Ok(mut q) = self.tapped.samples.try_lock() {
            q.extend(self.pending.drain(..));
            let extra = q.len().saturating_sub(FFT_SIZE);
            q.drain(..extra);
        } else if self.pending.len() > FFT_SIZE {
            // The UI has held the lock for ages; these are stale anyway.
            self.pending.clear();
        }
    }
}

// A `Source` is an `Iterator` of samples plus some facts about them.
impl<S: Source> Iterator for Tap<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.frame_pos == 0 {
            // Re-read at every frame start, in case it changes mid-file.
            self.channels = self.inner.channels().get();
            self.next_frame_gain();
        }
        let s = self.inner.next()? * self.gain;
        self.frame_sum += s;
        self.frame_pos += 1;
        if self.frame_pos >= self.channels {
            if !self.tapping {
                self.frame_sum = 0.0;
                self.frame_pos = 0;
                return Some(s);
            }
            self.pending.push(self.frame_sum / self.channels as f32);
            self.frame_sum = 0.0;
            self.frame_pos = 0;
            if self.pending.len() >= BATCH {
                self.hand_over();
            }
        }
        Some(s)
    }
}

// Everything else is passed straight through to the decoder.
impl<S: Source> Source for Tap<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.frame_sum = 0.0;
        self.frame_pos = 0;
        self.inner.try_seek(pos)
    }
}

// ───────────────────────────── Android ─────────────────────────────

/// Sound output on Android, straight through AAudio.
///
/// cpal (what rodio normally uses) can open AAudio, but it also calls into
/// Android's Java side, which only exists inside an app: in Termux there's
/// no Java VM, and it panics with "android context was not initialized".
/// So we open the stream with the `ndk` crate ourselves and let it pull
/// samples from a rodio mixer, which is all cpal was doing for us.
#[cfg(target_os = "android")]
mod android {
    use ndk::audio::{
        AudioCallbackResult, AudioDirection, AudioFormat, AudioPerformanceMode, AudioStream,
        AudioStreamBuilder,
    };
    use rodio::mixer::{self, Mixer};

    use super::{ChannelCount, SampleRate};

    pub struct Output {
        // Dropping the stream closes it.
        _stream: AudioStream,
    }

    pub fn open() -> Result<(Output, Mixer), String> {
        // Ask for 48 kHz stereo float. AAudio may hand us something else
        // (often the device's own rate); then open again with exactly what
        // it said, so our mixer matches the stream.
        let mut want = (48_000, 2, AudioFormat::PCM_Float);
        for _ in 0..3 {
            let (stream, mixer) = try_open(want)?;
            let got = (stream.sample_rate(), stream.channel_count(), stream.format());
            if got == want {
                stream.request_start().map_err(|e| e.to_string())?;
                return Ok((Output { _stream: stream }, mixer));
            }
            want = got;
        }
        Err(format!("AAudio wouldn't settle on a format (last: {want:?})"))
    }

    fn try_open(
        (rate, channels, format): (i32, i32, AudioFormat),
    ) -> Result<(AudioStream, Mixer), String> {
        let (Some(r), Some(c)) = (
            SampleRate::new(rate as u32),
            ChannelCount::new(channels as u16),
        ) else {
            return Err(format!("AAudio reported {rate} Hz, {channels} channels"));
        };
        if !matches!(format, AudioFormat::PCM_Float | AudioFormat::PCM_I16) {
            return Err(format!("unsupported AAudio format {format:?}"));
        }
        let (mixer, mut source) = mixer::mixer(c, r);
        let stream = AudioStreamBuilder::new()
            .map_err(|e| e.to_string())?
            .direction(AudioDirection::Output)
            .sample_rate(rate)
            .channel_count(channels)
            .format(format)
            // A music player doesn't need low latency; save battery.
            .performance_mode(AudioPerformanceMode::PowerSaving)
            // Called on AAudio's thread whenever it wants `frames` more
            // frames written to `data`.
            .data_callback(Box::new(move |_stream, data, frames| {
                let n = frames.max(0) as usize * channels as usize;
                // Silence when nothing is playing.
                let mut next = || source.next().unwrap_or(0.0);
                // SAFETY: AAudio gives us a buffer of `frames` frames of
                // `channels` samples each, in the format we opened with.
                unsafe {
                    if format == AudioFormat::PCM_Float {
                        let out = std::slice::from_raw_parts_mut(data as *mut f32, n);
                        out.iter_mut().for_each(|s| *s = next());
                    } else {
                        let out = std::slice::from_raw_parts_mut(data as *mut i16, n);
                        out.iter_mut()
                            .for_each(|s| *s = (next().clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
                    }
                }
                AudioCallbackResult::Continue
            }))
            .error_callback(Box::new(|_stream, _error| {}))
            .open_stream()
            .map_err(|e| e.to_string())?;
        Ok((stream, mixer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    /// One second of full-scale mono at 100 Hz, through a tap.
    fn tap(fade: &Arc<Gain>, start: f32) -> Tap<SamplesBuffer> {
        let src = SamplesBuffer::new(
            ChannelCount::new(1).unwrap(),
            SampleRate::new(100).unwrap(),
            vec![1.0; 100],
        );
        Tap::new(src, Arc::default(), fade.clone(), start)
    }

    #[test]
    fn fade_out_ramps_to_silence() {
        let fade = Arc::new(Gain::new(1.0));
        fade.fade_to(0.0, 0.5);
        let out: Vec<f32> = tap(&fade, 1.0).collect();
        // 0.5 s at 100 Hz: 50 frames down, a step of 0.02 each.
        assert!((out[0] - 0.98).abs() < 1e-4);
        assert!(out[25] > 0.4 && out[25] < 0.5);
        assert!(out[49..].iter().all(|&s| s.abs() < 1e-4));
    }

    #[test]
    fn fade_in_and_snap() {
        let fade = Arc::new(Gain::new(1.0));
        fade.fade_to(1.0, 0.25);
        let out: Vec<f32> = tap(&fade, 0.0).collect();
        assert!(out[0] < 0.05 && out[12] > 0.4 && out[12] < 0.6);
        assert!(out[25..].iter().all(|&s| (s - 1.0).abs() < 1e-4));
        // Secs 0: at once, as on play.
        let fade = Arc::new(Gain::new(1.0));
        fade.fade_to(1.0, 0.0);
        assert!(tap(&fade, 0.0).all(|s| (s - 1.0).abs() < 1e-4));
    }

    /// `secs` of a 440 Hz stereo sine at `rate`, the way a file is played.
    fn sine(rate: u32, secs: f32) -> Tap<Stretch<SamplesBuffer>> {
        let n = (secs * rate as f32) as usize;
        let samples: Vec<f32> = (0..n)
            .flat_map(|i| {
                let s = (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin();
                [s, s]
            })
            .collect();
        let src = SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(rate).unwrap(), samples);
        let stretched = Stretch::new(src, Arc::new(Speed::new()), Arc::default());
        Tap::new(stretched, Arc::default(), Arc::new(Gain::new(1.0)), 1.0)
    }

    #[test]
    fn next_track_at_another_rate_keeps_its_pitch() {
        // A 44.1 kHz track, then a 48 kHz one in the same player, as when
        // one file replaces another. The mixer must notice the new rate,
        // or the second plays slow and low.
        let (mixer, mut out) = rodio::mixer::mixer(ChannelCount::new(2).unwrap(), SampleRate::new(48_000).unwrap());
        let player = Player::connect_new(&mixer);
        player.append(sine(44_100, 5.0));
        player.play();
        out.by_ref().take(48_000).for_each(drop);
        // `clear` waits for the audio thread, so switch on another one,
        // as the UI does, while this one plays.
        let switch = std::thread::spawn(move || {
            player.clear();
            player.append(sine(48_000, 5.0));
            player.play();
            player
        });
        while !switch.is_finished() {
            out.by_ref().take(480).for_each(drop);
        }
        let _player = switch.join().unwrap();
        // Skip the switch, then count the left channel's zero crossings
        // over a second: 880 for 440 Hz.
        out.by_ref().take(48_000).for_each(drop);
        let left: Vec<f32> = out.by_ref().take(96_000).step_by(2).collect();
        let crossings = left.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        assert!((crossings as i32 - 880).abs() < 10, "{crossings}");
    }
}
