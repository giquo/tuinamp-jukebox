//! Recording a station to a file, like radio-tui's `r` and `R`.
//!
//! The file gets the stream exactly as the station sends it (minus the
//! song titles mixed into it, see `stream`), with no re-encoding, like
//! saving it from a browser's network tab. MP3 and AAC streams are just
//! frames one after another, so the bytes are already a playable file.
//! An Ogg stream (Opus, Vorbis) isn't: it needs its header pages at the
//! start, which the station sent when we tuned in (and again with every
//! new song), so `OggHeads` keeps them for the file to begin with.
//!
//! radio-tui asked mpv to dump its cache. Here the stream comes through
//! our own code, so `Recorder` keeps the last few minutes of it in memory
//! itself, for `R` to start back there: a song you're halfway through is
//! saved from its start.

use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// `R` reaches back at most this far, and the setting is clamped to it.
/// About 2.4 MB a minute at 320 kbps, so an hour is ~140 MB at most.
pub const MAX_BACK_MINUTES: u32 = 60;

/// Lives in the network thread's shared state: every chunk of the stream
/// goes through `feed`.
pub struct Recorder {
    /// Recent chunks, oldest first: when each arrived, where it starts in
    /// the stream (in bytes), and its bytes.
    back: VecDeque<(Instant, u64, Vec<u8>)>,
    /// Bytes received so far: where the next chunk starts.
    received: u64,
    keep: Duration,
    file: Option<Active>,
    /// Set when the stream starts with an Ogg page.
    ogg: Option<OggHeads>,
}

/// Where in the stream a recording starts.
pub enum From {
    /// As far back as is kept in memory (`R`).
    Back,
    /// At this byte (`r`: what's coming out of the speakers right now).
    Byte(u64),
}

struct Active {
    out: BufWriter<File>,
    path: PathBuf,
    started: Instant,
    /// Seconds of already-heard audio at the start of the file.
    back_secs: u64,
    /// The stream byte the file starts at.
    first_byte: u64,
    /// Bytes written before it: an Ogg stream's header pages.
    prefix: u64,
}

/// A recording, as the UI sees it.
pub struct Status {
    pub path: PathBuf,
    pub secs: u64,
}

impl Recorder {
    pub fn new(back_minutes: u32) -> Self {
        Self {
            back: VecDeque::new(),
            received: 0,
            keep: Duration::from_secs(60 * back_minutes.clamp(1, MAX_BACK_MINUTES) as u64),
            file: None,
            ogg: None,
        }
    }

    /// The first bytes of the stream, to tell its format when the station
    /// doesn't say.
    pub fn head(&self) -> &[u8] {
        self.back.front().map_or(&[], |(_, _, b)| b.as_slice())
    }

    /// A chunk just arrived: remember it, and write it if recording.
    /// An error stops the recording and is returned once.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), String> {
        let now = Instant::now();
        if self.received == 0 && bytes.starts_with(b"OggS") {
            self.ogg = Some(OggHeads::default());
        }
        if let Some(ogg) = &mut self.ogg {
            ogg.feed(bytes);
        }
        self.back.push_back((now, self.received, bytes.to_vec()));
        self.received += bytes.len() as u64;
        while self
            .back
            .front()
            .is_some_and(|(at, _, _)| now.duration_since(*at) > self.keep)
        {
            self.back.pop_front();
        }
        if let (Some(ogg), Some((_, oldest, _))) = (&mut self.ogg, self.back.front()) {
            ogg.forget_before(*oldest);
        }
        if let Some(a) = &mut self.file
            && let Err(e) = a.out.write_all(bytes)
        {
            self.file = None;
            return Err(t!("Recording stopped: {e}", e = e));
        }
        Ok(())
    }

    /// Start writing to `path`, beginning `from` there (as far as it's
    /// still in memory), at the first whole frame of `ext` audio.
    pub fn start(&mut self, path: PathBuf, from: From, ext: &str) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| t!("Can't create {path}: {e}", path = dir.display(), e = e))?;
        }
        let file =
            File::create(&path).map_err(|e| t!("Can't create {path}: {e}", path = path.display(), e = e))?;
        let mut out = BufWriter::new(file);
        let start = match from {
            From::Back => 0,
            From::Byte(b) => b,
        };
        let mut first = None;
        let mut first_byte = self.received.max(start);
        let mut head = Vec::new();
        for (at, offset, chunk) in &self.back {
            let end = offset + chunk.len() as u64;
            if end <= start {
                continue;
            }
            if first.is_none() {
                first = Some(*at);
                first_byte = start.max(*offset);
            }
            let skip = start.saturating_sub(*offset) as usize;
            head.extend_from_slice(&chunk[skip..]);
        }
        // Chunks start anywhere; a file that starts with half a frame
        // plays, but players then guess its length wrong.
        let skip = frame_start(&head, ext);
        first_byte += skip as u64;
        let write_err = |e: std::io::Error| t!("Can't write {path}: {e}", path = path.display(), e = e);
        // Starting past the song's own header pages: those go first.
        let prefix = match self.ogg.as_ref().and_then(|o| o.headers_at(first_byte)) {
            Some(headers) => {
                out.write_all(headers).map_err(write_err)?;
                headers.len() as u64
            }
            None => 0,
        };
        out.write_all(&head[skip..]).map_err(write_err)?;
        let back_secs = match from {
            From::Back => first.map_or(0, |at: Instant| at.elapsed().as_secs()),
            From::Byte(_) => 0,
        };
        self.file = Some(Active {
            out,
            path,
            started: Instant::now(),
            back_secs,
            first_byte,
            prefix,
        });
        Ok(())
    }

    /// Finish the file, ending it at stream byte `end` if given (what's
    /// been heard so far: the network is a few seconds ahead). Returns its
    /// path, or None if not recording.
    pub fn stop(&mut self, end: Option<u64>) -> Option<PathBuf> {
        let mut a = self.file.take()?;
        let _ = a.out.flush();
        if let Some(end) = end {
            let len = end.saturating_sub(a.first_byte) + a.prefix;
            let file = a.out.get_ref();
            if file.metadata().is_ok_and(|m| m.len() > len) {
                let _ = file.set_len(len);
            }
        }
        Some(a.path)
    }

    pub fn status(&self) -> Option<Status> {
        self.file.as_ref().map(|a| Status {
            path: a.path.clone(),
            secs: a.back_secs + a.started.elapsed().as_secs(),
        })
    }
}

/// An Ogg stream's header pages, for every song (chain) still in the
/// back buffer. A chain starts with a page marked "beginning of stream"
/// and its headers are the pages up to the first with audio, the first
/// whose granule position isn't 0.
#[derive(Default)]
struct OggHeads {
    /// Bytes not split into pages yet, and where they start in the stream.
    pending: Vec<u8>,
    at: u64,
    /// Where each chain starts, its header pages, and whether those are
    /// all in.
    chains: VecDeque<(u64, Vec<u8>, bool)>,
}

impl OggHeads {
    fn feed(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
        loop {
            let Some(i) = self.pending.windows(4).position(|w| w == b"OggS") else {
                // Keep a tail that may be the start of "OggS".
                let drop = self.pending.len().saturating_sub(3);
                self.pending.drain(..drop);
                self.at += drop as u64;
                return;
            };
            self.pending.drain(..i);
            self.at += i as u64;
            let p = &self.pending;
            if p.len() < 27 || p.len() < 27 + p[26] as usize {
                return;
            }
            let segs = p[26] as usize;
            let len = 27 + segs + p[27..27 + segs].iter().map(|&l| l as usize).sum::<usize>();
            if p.len() < len {
                return;
            }
            let bos = p[5] & 2 != 0;
            let granule = u64::from_le_bytes(p[6..14].try_into().unwrap());
            if bos {
                self.chains.push_back((self.at, p[..len].to_vec(), false));
            } else if let Some((_, headers, done)) = self.chains.back_mut()
                && !*done
            {
                if granule == 0 {
                    headers.extend_from_slice(&p[..len]);
                } else {
                    *done = true;
                }
            }
            self.pending.drain(..len);
            self.at += len as u64;
        }
    }

    /// Chains that ended before `byte` aren't needed any more.
    fn forget_before(&mut self, byte: u64) {
        while self.chains.get(1).is_some_and(|c| c.0 <= byte) {
            self.chains.pop_front();
        }
    }

    /// The header pages a file starting at stream byte `byte` needs: its
    /// chain's, unless it starts right at them.
    fn headers_at(&self, byte: u64) -> Option<&[u8]> {
        let (start, headers, _) = self.chains.iter().rev().find(|c| c.0 <= byte)?;
        (*start != byte).then_some(headers.as_slice())
    }
}

/// Where the first whole frame starts in `data` (0 if none is found in
/// the first 64 KB, or for formats we don't look into). A match counts only
/// if another frame header follows right where it says it ends.
fn frame_start(data: &[u8], ext: &str) -> usize {
    let len_at: fn(&[u8]) -> Option<usize> = match ext {
        "mp3" => mp3_frame_len,
        "aac" => adts_frame_len,
        "ogg" | "opus" => {
            return data
                .windows(4)
                .take(64 * 1024)
                .position(|w| w == b"OggS")
                .unwrap_or(0);
        }
        _ => return 0,
    };
    (0..data.len().min(64 * 1024))
        .find(|&i| {
            len_at(&data[i..])
                .and_then(|n| data.get(i + n..))
                .is_some_and(|next| next.len() < 4 || len_at(next).is_some())
        })
        .unwrap_or(0)
}

/// Length of the MPEG audio (layer II/III) frame whose header starts `d`.
fn mp3_frame_len(d: &[u8]) -> Option<usize> {
    let &[0xFF, b1, b2, ..] = d else { return None };
    if b1 & 0xE0 != 0xE0 {
        return None;
    }
    let version = (b1 >> 3) & 3; // 3 MPEG-1, 2 MPEG-2, 0 MPEG-2.5
    let layer = (b1 >> 1) & 3; // 1 III, 2 II
    let (bitrate, rate) = ((b2 >> 4) as usize, ((b2 >> 2) & 3) as usize);
    if version == 1 || !(layer == 1 || layer == 2) || bitrate == 0 || bitrate == 15 || rate == 3 {
        return None;
    }
    const V1_L3: [u32; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const V1_L2: [u32; 15] = [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
    ];
    const V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let kbps = match (version, layer) {
        (3, 1) => V1_L3[bitrate],
        (3, _) => V1_L2[bitrate],
        _ => V2[bitrate],
    };
    let hz = [44_100, 48_000, 32_000][rate]
        >> match version {
            3 => 0,
            2 => 1,
            _ => 2,
        };
    // Samples per frame / 8: 144 for MPEG-1 and layer II, 72 for MPEG-2 layer III.
    let factor = if version != 3 && layer == 1 { 72 } else { 144 };
    let padding = ((b2 >> 1) & 1) as u32;
    Some((factor * kbps * 1000 / hz + padding) as usize)
}

/// Length of the ADTS (AAC) frame whose header starts `d`.
fn adts_frame_len(d: &[u8]) -> Option<usize> {
    let &[0xFF, b1, _, b3, b4, b5, ..] = d else {
        return None;
    };
    if b1 & 0xF6 != 0xF0 {
        return None; // not 12 sync bits and layer 00
    }
    let len = ((b3 as usize & 0x03) << 11) | ((b4 as usize) << 3) | (b5 as usize >> 5);
    (len >= 7).then_some(len)
}

/// File extension for a stream: from its Content-Type, or else by looking
/// at its first bytes.
pub fn extension(mime: &str, head: &[u8]) -> &'static str {
    // Ogg Opus is sent as "audio/ogg" too; `.opus` says which.
    if head.starts_with(b"OggS") && head[..head.len().min(128)].windows(8).any(|w| w == b"OpusHead") {
        return "opus";
    }
    let mime = mime.to_ascii_lowercase();
    match mime.as_str() {
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" | "audio/x-mpeg" => return "mp3",
        "audio/aac" | "audio/aacp" | "audio/x-aac" => return "aac",
        "audio/ogg" | "application/ogg" | "audio/vorbis" => return "ogg",
        "audio/opus" => return "opus",
        "audio/flac" | "audio/x-flac" => return "flac",
        _ => {}
    }
    match head {
        [b'O', b'g', b'g', b'S', ..] => "ogg",
        [b'f', b'L', b'a', b'C', ..] => "flac",
        [b'I', b'D', b'3', ..] => "mp3",
        // A frame sync: 12 set bits. Layer bits 00 means AAC (ADTS), else MP3.
        [0xFF, b, ..] if b & 0xF0 == 0xF0 && b & 0x06 == 0 => "aac",
        [0xFF, b, ..] if b & 0xE0 == 0xE0 => "mp3",
        _ => "audio",
    }
}

/// `<dir>/<station> - <track> - <YYYY-MM-DD HH.MM.SS>.<ext>`, with
/// characters that break file names replaced. Same names as radio-tui.
pub fn recording_path(
    dir: &Path,
    station: &str,
    track: Option<&str>,
    stamp: &str,
    ext: &str,
) -> PathBuf {
    let mut name = clean_name(station);
    if name.is_empty() {
        name = "radio".to_string();
    }
    if let Some(track) = track.map(clean_name).filter(|t| !t.is_empty()) {
        name.push_str(" - ");
        name.push_str(&track);
    }
    let name: String = name.chars().take(150).collect();
    dir.join(format!("{} - {stamp}.{ext}", name.trim_end()))
}

fn clean_name(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c| c == '.' || c == '-' || c == ' ')
        .to_string()
}

/// Local time as `YYYY-MM-DD HH.MM.SS`.
#[cfg(unix)]
pub fn local_stamp() -> String {
    // Safety: `time` with a null pointer just returns the time, and
    // `localtime_r` only writes into the `tm` we hand it.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
        return now.to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}.{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// Windows has the local time itself: `GetLocalTime` from kernel32, which
/// every Windows program links to, so no crate is needed for it.
#[cfg(windows)]
pub fn local_stamp() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        weekday: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut t = SystemTime::default();
    // Safety: `GetLocalTime` only writes the struct we hand it.
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// Anywhere else without libc: seconds since 1970 still sort and don't clash.
#[cfg(not(any(unix, windows)))]
pub fn local_stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
        .to_string()
}

/// Where recordings go unless the settings say otherwise.
pub fn default_dir() -> PathBuf {
    dirs::audio_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tuinamp-radio")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(extension("audio/mpeg", &[]), "mp3");
        assert_eq!(extension("AUDIO/AACP", &[]), "aac");
        assert_eq!(extension("", b"OggS...."), "ogg");
        assert_eq!(extension("audio/ogg", b"OggS\0\x02...OpusHead"), "opus");
        assert_eq!(
            extension("application/octet-stream", &[0xFF, 0xFB, 0x90]),
            "mp3"
        );
        assert_eq!(extension("", &[0xFF, 0xF1, 0x50]), "aac");
        assert_eq!(extension("", b"junk"), "audio");
    }

    /// An Ogg page: `bos` marks a chain's first, granule 0 a header page.
    fn ogg_page(bos: bool, granule: u64, body: &[u8]) -> Vec<u8> {
        let mut p = b"OggS\0".to_vec();
        p.push(if bos { 2 } else { 0 });
        p.extend(granule.to_le_bytes());
        p.extend([0; 12]);
        p.push(1);
        p.push(body.len() as u8);
        p.extend_from_slice(body);
        p
    }

    #[test]
    fn ogg_recording_starts_with_its_songs_headers() {
        let song1 = [
            ogg_page(true, 0, b"OpusHead1"),
            ogg_page(false, 0, b"OpusTags1"),
            ogg_page(false, 960, b"audio1a"),
            ogg_page(false, 1920, b"audio1b"),
        ];
        let song2 = [ogg_page(true, 0, b"OpusHead2"), ogg_page(false, 0, b"OpusTags2"), ogg_page(false, 960, b"audio2")];
        let stream: Vec<u8> = song1.iter().chain(&song2).flatten().copied().collect();
        let mut rec = Recorder::new(5);
        // In odd-sized chunks, as the network gives them.
        for chunk in stream.chunks(7) {
            rec.feed(chunk).unwrap();
        }
        let heads = rec.ogg.as_ref().unwrap();
        let at = |i: usize| song1.iter().chain(&song2).take(i).map(Vec::len).sum::<usize>() as u64;
        let song1_heads = [song1[0].clone(), song1[1].clone()].concat();
        assert_eq!(heads.headers_at(at(3)), Some(&song1_heads[..]));
        assert_eq!(heads.headers_at(at(0)), None); // starts at them
        let song2_heads = [song2[0].clone(), song2[1].clone()].concat();
        assert_eq!(heads.headers_at(at(6)), Some(&song2_heads[..]));

        // A recording from the middle of song 1 plays: headers, then audio.
        let dir = std::env::temp_dir().join(format!("tuinamp-rec-ogg-{}", std::process::id()));
        let path = dir.join("x.opus");
        rec.start(path.clone(), From::Byte(at(3) - 3), "opus").unwrap();
        rec.stop(Some(at(4)));
        let file = fs::read(&path).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(file, [song1_heads, song1[3].clone()].concat());
    }

    #[test]
    fn starts_on_a_whole_frame() {
        // MPEG-1 layer III, 128 kbps, 44.1 kHz, no padding: 417 bytes.
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.resize(417, 0);
        assert_eq!(mp3_frame_len(&frame), Some(417));
        let mut data = vec![1, 2, 0xFF, 0xFB, 9]; // junk, with a fake sync in it
        data.extend(&frame);
        data.extend(&frame);
        assert_eq!(frame_start(&data, "mp3"), 5);
        assert_eq!(frame_start(b"xxOggS..", "ogg"), 2);
        assert_eq!(frame_start(b"anything", "flac"), 0);
    }

    #[test]
    fn path_strips_separators_and_skips_empty_track() {
        let dir = Path::new("/rec");
        let path = recording_path(
            dir,
            "Soma/FM: Groove",
            Some("  A / B  "),
            "2026-11-09 21.14.00",
            "mp3",
        );
        assert_eq!(
            path,
            PathBuf::from("/rec/Soma-FM- Groove - A - B - 2026-11-09 21.14.00.mp3")
        );
        assert_eq!(
            recording_path(dir, "BBC", Some(" "), "x", "aac"),
            PathBuf::from("/rec/BBC - x.aac")
        );
        assert_eq!(
            recording_path(dir, "..", None, "x", "ogg"),
            PathBuf::from("/rec/radio - x.ogg")
        );
    }

    #[test]
    fn back_buffer_and_recording() {
        let dir = std::env::temp_dir().join(format!("tuinamp-rec-test-{}", std::process::id()));
        let mut r = Recorder::new(5);
        r.feed(b"old ").unwrap();
        r.start(dir.join("a.mp3"), From::Back, "audio").unwrap();
        r.feed(b"new").unwrap();
        let path = r.stop(None).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"old new");
        // "old new" is bytes 0-6; start at 4, mid-chunk.
        r.start(dir.join("b.mp3"), From::Byte(4), "audio").unwrap();
        r.feed(b"!?").unwrap();
        // Heard up to byte 8: the "?" is cut.
        let path = r.stop(Some(8)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new!");
        assert!(r.stop(None).is_none());
        let _ = fs::remove_dir_all(dir);
    }
}
