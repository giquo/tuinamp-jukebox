//! HLS stations (`.m3u8`): the stream comes in pieces.
//!
//! An HLS station is a playlist of short pieces ("segments", a few
//! seconds each) that it keeps adding to at the end; we fetch it again
//! every few seconds and download the new pieces as they appear. A
//! "master" playlist lists the same station at several qualities
//! instead, each with a playlist of its own; we take the best one with
//! no video in it.
//!
//! The pieces are MPEG-TS (`.ts`, the TV format: 188-byte packets, each
//! of one numbered stream) or plain ADTS (`.aac`). From a `.ts` we keep
//! the audio stream's bytes; from either, the ID3 tags some stations put
//! the song title in. What's left is an ordinary ADTS (or MP3) stream,
//! which goes on to the recorder and decoder like any other station's.
//!
//! Not done: encrypted streams (`#EXT-X-KEY`) and fragmented MP4 pieces
//! (`#EXT-X-MAP`); both stop with a message saying so.

use std::{io::Read, thread, time::Duration};

use super::stream::{Feed, get};

/// How far back from the end of a live playlist we start: the pieces
/// already there, as players do, so there's a few seconds in hand.
const LIVE_EDGE: u64 = 3;
/// Bytes per piece handed on at a time.
const CHUNK: usize = 16 * 1024;
const PLAYLIST_MAX_BYTES: u64 = 1024 * 1024;
const SEGMENT_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// Pieces in a row that fail to download before we give up.
const MAX_FAILED: u32 = 5;

/// `rel` as an absolute address, if it was relative to `base`.
pub fn join(base: &str, rel: &str) -> String {
    if rel.contains("://") {
        return rel.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    if let Some(r) = rel.strip_prefix("//") {
        return format!("{scheme}://{r}");
    }
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..host_end];
    if rel.starts_with('/') {
        return format!("{scheme}://{host}{rel}");
    }
    let path = rest[host_end..].split(['?', '#']).next().unwrap_or("");
    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    let dir = if dir.is_empty() { "/" } else { dir };
    format!("{scheme}://{host}{dir}{rel}")
}

// ───────────────────────────── playlists ─────────────────────────────

#[derive(Debug, PartialEq)]
enum Playlist {
    Master(Master),
    Media(Media),
}

#[derive(Debug, PartialEq, Default)]
struct Master {
    variants: Vec<Variant>,
    /// Audio-only renditions: group id and address.
    audio: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Default)]
struct Variant {
    uri: String,
    bandwidth: Option<u64>,
    codecs: String,
    /// The group of audio renditions it plays with.
    audio: Option<String>,
}

#[derive(Debug, PartialEq, Default)]
struct Media {
    /// Seconds a piece lasts at most: how often to look for new ones.
    target: f64,
    /// The first piece's number; they count up from it.
    sequence: u64,
    segments: Vec<String>,
    /// No more pieces will come (a recording, not a live station).
    ended: bool,
    encrypted: bool,
    /// Fragmented MP4 pieces, which need their `#EXT-X-MAP` first.
    fmp4: bool,
}

/// `KEY=value,KEY="quoted, value"` into pairs.
fn attributes(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let (mut key, mut value, mut in_value, mut quoted) =
        (String::new(), String::new(), false, false);
    for c in text.chars().chain([',']) {
        match c {
            '"' if in_value => quoted = !quoted,
            ',' if !quoted => {
                if !key.is_empty() {
                    out.push((key.trim().to_ascii_uppercase(), value.trim().to_string()));
                }
                key.clear();
                value.clear();
                in_value = false;
            }
            '=' if !in_value => in_value = true,
            c if in_value => value.push(c),
            c => key.push(c),
        }
    }
    out
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn parse(text: &str) -> Playlist {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if text.contains("#EXT-X-STREAM-INF") {
        let mut m = Master::default();
        let mut pending: Option<Variant> = None;
        for l in lines {
            if let Some(a) = l.strip_prefix("#EXT-X-STREAM-INF:") {
                let a = attributes(a);
                pending = Some(Variant {
                    uri: String::new(),
                    bandwidth: attr(&a, "BANDWIDTH").and_then(|b| b.parse().ok()),
                    codecs: attr(&a, "CODECS").unwrap_or("").to_ascii_lowercase(),
                    audio: attr(&a, "AUDIO").map(String::from),
                });
            } else if let Some(a) = l.strip_prefix("#EXT-X-MEDIA:") {
                let a = attributes(a);
                if attr(&a, "TYPE") == Some("AUDIO")
                    && let (Some(g), Some(uri)) = (attr(&a, "GROUP-ID"), attr(&a, "URI"))
                {
                    // The default rendition of a group goes first.
                    let entry = (g.to_string(), uri.to_string());
                    if attr(&a, "DEFAULT") == Some("YES") {
                        m.audio.insert(0, entry);
                    } else {
                        m.audio.push(entry);
                    }
                }
            } else if !l.starts_with('#')
                && let Some(mut v) = pending.take()
            {
                v.uri = l.to_string();
                m.variants.push(v);
            }
        }
        return Playlist::Master(m);
    }
    let mut m = Media {
        target: 6.0,
        ..Media::default()
    };
    for l in lines {
        if let Some(v) = l.strip_prefix("#EXT-X-TARGETDURATION:") {
            m.target = v.trim().parse().unwrap_or(6.0);
        } else if let Some(v) = l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            m.sequence = v.trim().parse().unwrap_or(0);
        } else if l.starts_with("#EXT-X-ENDLIST") {
            m.ended = true;
        } else if let Some(a) = l.strip_prefix("#EXT-X-KEY:") {
            m.encrypted |= attr(&attributes(a), "METHOD").is_some_and(|v| v != "NONE");
        } else if l.starts_with("#EXT-X-MAP") {
            m.fmp4 = true;
        } else if !l.starts_with('#') {
            m.segments.push(l.to_string());
        }
    }
    Playlist::Media(m)
}

/// The variant to play: the best one without video. A TV channel's
/// streams all have video: then its audio rendition, or else the
/// lightest stream (only its sound gets played). With its bandwidth.
fn choose(m: &Master) -> Option<(String, Option<u64>)> {
    let video = |c: &str| ["avc", "hvc", "hev", "vp0", "av01", "mp4v"].iter().any(|v| c.contains(v));
    if let Some(v) = m
        .variants
        .iter()
        .filter(|v| !video(&v.codecs))
        .max_by_key(|v| v.bandwidth.unwrap_or(0))
    {
        return Some((v.uri.clone(), v.bandwidth));
    }
    let v = m
        .variants
        .iter()
        .min_by_key(|v| v.bandwidth.unwrap_or(u64::MAX))?;
    if let Some(group) = &v.audio
        && let Some((_, uri)) = m.audio.iter().find(|(g, _)| g == group)
    {
        return Some((uri.clone(), None));
    }
    Some((v.uri.clone(), v.bandwidth))
}

// ───────────────────────────── fetching ─────────────────────────────

/// A playlist's text, and its address after redirects.
fn fetch_playlist(agent: &ureq::Agent, url: &str) -> Result<(String, String), String> {
    let resp = get(agent, url)?;
    let url = resp.get_url().to_string();
    let mut text = String::new();
    resp.into_reader()
        .take(PLAYLIST_MAX_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| t!("Can't read the playlist: {e}", e = e))?;
    Ok((url, text))
}

fn fetch_segment(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    get(agent, url)?
        .into_reader()
        .take(SEGMENT_MAX_BYTES)
        .read_to_end(&mut data)
        .map_err(|e| t!("Connection lost: {e}", e = e))?;
    Ok(data)
}

/// Wait `secs`, a little at a time. False if told to stop meanwhile.
fn wait(feed: &Feed, secs: f64) -> bool {
    let end = std::time::Instant::now() + Duration::from_secs_f64(secs.clamp(0.5, 30.0));
    while std::time::Instant::now() < end {
        if feed.stopped() {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    !feed.stopped()
}

/// Play the HLS station whose playlist `playlist` came from `url`, until
/// it ends or we're told to stop.
pub fn play(agent: &ureq::Agent, url: String, playlist: String, feed: &Feed) -> Result<(), String> {
    let (mut url, mut text) = (url, playlist);
    // A master playlist (or, rarely, one more) leads to the pieces'.
    for _ in 0..3 {
        let Playlist::Master(m) = parse(&text) else {
            break;
        };
        let (uri, bandwidth) = choose(&m).ok_or(t!("The playlist has no stream in it"))?;
        feed.set_bitrate(bandwidth.map(|b| ((b + 500) / 1000) as u32));
        (url, text) = fetch_playlist(agent, &join(&url, &uri))?;
    }
    feed.set_transport("HLS");
    let mut demux = Demux::default();
    let mut next: Option<u64> = None;
    let mut failed = 0;
    loop {
        let Playlist::Media(m) = parse(&text) else {
            return Err(t!("The playlist has no stream in it").into());
        };
        if m.encrypted {
            return Err(t!("Encrypted HLS streams aren't supported").into());
        }
        if m.fmp4 {
            return Err(t!("HLS streams in MP4 pieces aren't supported yet").into());
        }
        let end = m.sequence + m.segments.len() as u64;
        let live_edge = end.saturating_sub(LIVE_EDGE).max(m.sequence);
        let start = match next {
            None if m.ended => m.sequence,
            None => live_edge,
            // Fell behind what the playlist still has: its oldest.
            Some(n) if n < m.sequence => m.sequence,
            // Numbers ahead of the playlist's: the station started over.
            Some(n) if n > end => live_edge,
            Some(n) => n,
        };
        let mut got_new = false;
        for (i, seg) in m.segments.iter().enumerate() {
            let seq = m.sequence + i as u64;
            if seq < start {
                continue;
            }
            if feed.stopped() {
                return Ok(());
            }
            next = Some(seq + 1);
            got_new = true;
            let seg_url = join(&url, seg);
            let data = match fetch_segment(agent, &seg_url).or_else(|_| fetch_segment(agent, &seg_url)) {
                Ok(d) => d,
                Err(e) => {
                    // A gap in the sound, but the station plays on.
                    failed += 1;
                    if failed >= MAX_FAILED {
                        return Err(e);
                    }
                    continue;
                }
            };
            failed = 0;
            let piece = demux.piece(&data)?;
            if let Some(title) = piece.title {
                feed.set_title(Some(title));
            }
            for chunk in piece.audio.chunks(CHUNK) {
                if !feed.send(chunk) {
                    return Ok(());
                }
            }
        }
        if m.ended && next.is_some_and(|n| n >= end) {
            return Err(t!("The station stopped sending").into());
        }
        // The spec's pace: a piece's length, or half if nothing was new.
        if !wait(feed, if got_new { m.target } else { m.target / 2.0 }) {
            return Ok(());
        }
        let mut tries = 0;
        (url, text) = loop {
            match fetch_playlist(agent, &url) {
                Ok(r) => break r,
                Err(e) => {
                    tries += 1;
                    if tries >= 3 {
                        return Err(e);
                    }
                    if !wait(feed, 1.0) {
                        return Ok(());
                    }
                }
            }
        };
    }
}

// ───────────────────────────── pieces ─────────────────────────────

/// A piece, made ready for the decoder.
#[derive(Debug, Default, PartialEq)]
struct Piece {
    audio: Vec<u8>,
    /// A song title from an ID3 tag in it.
    title: Option<String>,
}

const TS_PACKET: usize = 188;

/// MPEG-TS stream types (ISO 13818-1 table 2-34 and the ones since).
const TYPE_MPEG1_AUDIO: u8 = 0x03;
const TYPE_MPEG2_AUDIO: u8 = 0x04;
const TYPE_ADTS: u8 = 0x0F;
const TYPE_LATM: u8 = 0x11;
const TYPE_ID3: u8 = 0x15;

/// What we know of a `.ts` station's streams: the program table's and
/// the audio's and ID3 tags' numbers (PIDs). Kept from piece to piece.
#[derive(Default)]
struct Demux {
    pmt: Option<u16>,
    audio: Option<u16>,
    id3: Option<u16>,
    /// The ID3 tag being put together from its packets.
    tag: Vec<u8>,
}

impl Demux {
    fn piece(&mut self, data: &[u8]) -> Result<Piece, String> {
        let ts = data.len() >= TS_PACKET
            && data[0] == 0x47
            && (data.len() < 2 * TS_PACKET || data[TS_PACKET] == 0x47);
        if ts {
            return self.transport_stream(data);
        }
        if data.starts_with(b"ftyp") || data.get(4..8).is_some_and(|b| b == b"ftyp" || b == b"styp" || b == b"moof") {
            return Err(t!("HLS streams in MP4 pieces aren't supported yet").into());
        }
        // ADTS (or MP3), maybe with ID3 tags in front.
        let mut piece = Piece::default();
        let mut rest = data;
        while let Some(len) = id3_len(rest) {
            if let Some(t) = id3_title(&rest[..len.min(rest.len())]) {
                piece.title = Some(t);
            }
            rest = &rest[len.min(rest.len())..];
        }
        piece.audio = rest.to_vec();
        Ok(piece)
    }

    fn transport_stream(&mut self, data: &[u8]) -> Result<Piece, String> {
        let mut piece = Piece::default();
        for p in data.as_chunks::<TS_PACKET>().0 {
            if p[0] != 0x47 {
                continue;
            }
            let start = p[1] & 0x40 != 0;
            let pid = u16::from(p[1] & 0x1F) << 8 | u16::from(p[2]);
            let adaptation = (p[3] >> 4) & 3;
            if adaptation & 1 == 0 {
                continue; // no payload
            }
            let at = if adaptation == 3 { 5 + p[4] as usize } else { 4 };
            let Some(payload) = p.get(at..) else {
                continue;
            };
            if pid == 0 && start {
                self.pmt = pat(payload).or(self.pmt);
            } else if Some(pid) == self.pmt && start {
                let (audio, id3, latm) = pmt(payload);
                if self.audio.is_none() && latm {
                    return Err(t!("HLS streams in LATM aren't supported yet").into());
                }
                self.audio = audio.or(self.audio);
                self.id3 = id3.or(self.id3);
            } else if Some(pid) == self.audio {
                piece.audio.extend_from_slice(if start { pes_payload(payload) } else { payload });
            } else if Some(pid) == self.id3 {
                if start {
                    self.finish_tag(&mut piece);
                    self.tag.extend_from_slice(pes_payload(payload));
                } else {
                    self.tag.extend_from_slice(payload);
                }
            }
        }
        // Pieces start with whole packets, so a tag ends with its piece.
        self.finish_tag(&mut piece);
        if self.audio.is_none() {
            return Err(t!("No audio in this HLS stream").into());
        }
        Ok(piece)
    }

    fn finish_tag(&mut self, piece: &mut Piece) {
        if let Some(t) = id3_title(&self.tag) {
            piece.title = Some(t);
        }
        self.tag.clear();
    }
}

/// A table section, after the pointer byte a section's first packet has.
fn section(payload: &[u8]) -> Option<&[u8]> {
    let s = payload.get(1 + *payload.first()? as usize..)?;
    let len = (usize::from(s.get(1)? & 0x0F) << 8) | usize::from(*s.get(2)?);
    // Up to the CRC at the end.
    s.get(..(3 + len).checked_sub(4)?)
}

/// The program table's PID from the PAT: the first program's.
fn pat(payload: &[u8]) -> Option<u16> {
    let s = section(payload)?;
    s.get(8..)?
        .as_chunks::<4>()
        .0
        .iter()
        .find(|e| e[0] != 0 || e[1] != 0) // program 0 is the network's
        .map(|e| u16::from(e[2] & 0x1F) << 8 | u16::from(e[3]))
}

/// The audio's PID and the ID3 tags' from the PMT, and whether the audio
/// is AAC in LATM, which we don't read.
fn pmt(payload: &[u8]) -> (Option<u16>, Option<u16>, bool) {
    let (mut audio, mut id3, mut latm) = (None, None, false);
    let Some(s) = section(payload) else {
        return (None, None, false);
    };
    let info = s.get(10..12).map_or(0, |b| (usize::from(b[0] & 0x0F) << 8) | usize::from(b[1]));
    let mut i = 12 + info;
    while let Some(e) = s.get(i..i + 5) {
        let pid = u16::from(e[1] & 0x1F) << 8 | u16::from(e[2]);
        match e[0] {
            TYPE_ADTS | TYPE_MPEG1_AUDIO | TYPE_MPEG2_AUDIO if audio.is_none() => audio = Some(pid),
            TYPE_LATM => latm = true,
            TYPE_ID3 if id3.is_none() => id3 = Some(pid),
            _ => {}
        }
        i += 5 + ((usize::from(e[3] & 0x0F) << 8) | usize::from(e[4]));
    }
    (audio, id3, latm && audio.is_none())
}

/// What's after a PES packet's header.
fn pes_payload(p: &[u8]) -> &[u8] {
    if p.len() < 9 || p[..3] != [0, 0, 1] {
        return &[];
    }
    p.get(9 + p[8] as usize..).unwrap_or(&[])
}

/// An ID3v2 tag's whole length, if `data` starts with one.
fn id3_len(data: &[u8]) -> Option<usize> {
    if data.len() < 10 || !data.starts_with(b"ID3") {
        return None;
    }
    let size = data[6..10].iter().fold(0usize, |n, &b| n << 7 | (b & 0x7F) as usize);
    let footer = if data[5] & 0x10 != 0 { 10 } else { 0 };
    Some(10 + size + footer)
}

/// "Artist - Title" from an ID3v2.3/2.4 tag's TPE1 and TIT2, or the title
/// alone.
fn id3_title(tag: &[u8]) -> Option<String> {
    let len = id3_len(tag)?.min(tag.len());
    let version = tag[3];
    if !(3..=4).contains(&version) {
        return None;
    }
    let mut i = 10;
    if tag[5] & 0x40 != 0 {
        // An extended header: its size counts itself in 2.4, not in 2.3.
        let b = tag.get(10..14)?;
        i += if version == 4 {
            b.iter().fold(0usize, |n, &b| n << 7 | (b & 0x7F) as usize)
        } else {
            4 + u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
        };
    }
    let (mut artist, mut title) = (None, None);
    while let Some(h) = tag.get(i..i + 10).filter(|_| i + 10 <= len) {
        if h[0] == 0 {
            break; // padding
        }
        let size = if version == 4 {
            h[4..8].iter().fold(0usize, |n, &b| n << 7 | (b & 0x7F) as usize)
        } else {
            u32::from_be_bytes([h[4], h[5], h[6], h[7]]) as usize
        };
        let Some(body) = tag.get(i + 10..i + 10 + size) else {
            break;
        };
        match &h[..4] {
            b"TIT2" => title = id3_text(body),
            b"TPE1" => artist = id3_text(body),
            _ => {}
        }
        i += 10 + size;
    }
    match (artist, title?) {
        (Some(a), t) => Some(format!("{a} - {t}")),
        (None, t) => Some(t),
    }
}

/// A text frame's text: its first byte says how it's written.
fn id3_text(body: &[u8]) -> Option<String> {
    let (&enc, text) = body.split_first()?;
    let utf16 = |b: &[u8], be: bool| {
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    let s = match enc {
        0 => text.iter().map(|&b| b as char).collect(),
        1 => match text {
            [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
            [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
            _ => utf16(text, true),
        },
        2 => utf16(text, true),
        _ => String::from_utf8_lossy(text).into_owned(),
    };
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    // Several values are split by NULs in 2.4: the first is enough.
    let s = s.split('\0').next().unwrap_or(s).trim();
    (!s.is_empty()).then(|| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_addresses() {
        let base = "https://a.example/live/hls/master.m3u8?token=1";
        assert_eq!(join(base, "low.m3u8"), "https://a.example/live/hls/low.m3u8");
        assert_eq!(join(base, "/x/seg1.ts"), "https://a.example/x/seg1.ts");
        assert_eq!(join(base, "//cdn.example/s.ts"), "https://cdn.example/s.ts");
        assert_eq!(join(base, "http://b.example/s.ts"), "http://b.example/s.ts");
        assert_eq!(join("http://a.example", "s.ts"), "http://a.example/s.ts");
        assert_eq!(join("http://a.example:8000?x", "s.ts"), "http://a.example:8000/s.ts");
    }

    #[test]
    fn master_picks_best_audio() {
        let text = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=107000,CODECS=\"mp4a.40.2\"\nlo.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=280000,CODECS=\"mp4a.40.2\"\nhi.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=900000,CODECS=\"avc1.4d401f,mp4a.40.2\"\nvideo.m3u8\n";
        let Playlist::Master(m) = parse(text) else { panic!() };
        assert_eq!(m.variants.len(), 3);
        assert_eq!(choose(&m), Some(("hi.m3u8".into(), Some(280000))));
    }

    #[test]
    fn video_only_master_uses_the_audio_rendition() {
        let text = "#EXTM3U\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"x\",URI=\"other.m3u8\"\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"y\",DEFAULT=YES,URI=\"audio.m3u8\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=2000000,CODECS=\"avc1.64001f,mp4a.40.2\",AUDIO=\"aud\"\nhd.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=800000,CODECS=\"avc1.4d401e,mp4a.40.2\",AUDIO=\"aud\"\nsd.m3u8\n";
        let Playlist::Master(m) = parse(text) else { panic!() };
        assert_eq!(choose(&m), Some(("audio.m3u8".into(), None)));
    }

    #[test]
    fn media_playlist() {
        let text = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n\
            #EXT-X-MEDIA-SEQUENCE:662447\n#EXT-X-KEY:METHOD=NONE\n\
            #EXTINF:4.000,\n/a/662447.ts\n#EXTINF:4.000,\n/a/662448.ts\n";
        assert_eq!(
            parse(text),
            Playlist::Media(Media {
                target: 4.0,
                sequence: 662447,
                segments: vec!["/a/662447.ts".into(), "/a/662448.ts".into()],
                ..Media::default()
            })
        );
        let Playlist::Media(m) = parse("#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXT-X-ENDLIST\n") else {
            panic!()
        };
        assert!(m.encrypted && m.ended);
    }

    #[test]
    fn attributes_with_commas_in_quotes() {
        assert_eq!(
            attributes("BANDWIDTH=1,CODECS=\"a,b\",x=y"),
            vec![
                ("BANDWIDTH".into(), "1".into()),
                ("CODECS".into(), "a,b".into()),
                ("X".into(), "y".into())
            ]
        );
    }

    /// An ID3v2.4 tag with these text frames (UTF-8).
    fn id3(frames: &[(&[u8; 4], &str)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (id, text) in frames {
            body.extend_from_slice(*id);
            let len = text.len() + 1;
            body.extend([0, 0, (len >> 7) as u8, (len & 0x7F) as u8, 0, 0, 3]);
            body.extend(text.as_bytes());
        }
        let n = body.len();
        let mut tag = b"ID3\x04\x00\x00".to_vec();
        tag.extend([0, 0, (n >> 7) as u8, (n & 0x7F) as u8]);
        tag.extend(body);
        tag
    }

    #[test]
    fn id3_titles() {
        assert_eq!(
            id3_title(&id3(&[(b"TPE1", "Band"), (b"TIT2", "Canción")])).as_deref(),
            Some("Band - Canción")
        );
        assert_eq!(id3_title(&id3(&[(b"PRIV", "x")])), None);
        // Latin-1 and UTF-16 with a BOM.
        assert_eq!(id3_text(b"\x00Canci\xf3n").as_deref(), Some("Canción"));
        assert_eq!(id3_text(b"\x01\xff\xfeA\x00b\x00").as_deref(), Some("Ab"));
    }

    #[test]
    fn aac_piece_loses_its_id3() {
        let mut data = id3(&[(b"TIT2", "Song")]);
        data.extend([0xFF, 0xF1, 1, 2, 3]);
        let piece = Demux::default().piece(&data).unwrap();
        assert_eq!(piece.audio, vec![0xFF, 0xF1, 1, 2, 3]);
        assert_eq!(piece.title.as_deref(), Some("Song"));
    }

    /// A TS packet of `pid` carrying `payload` (padded with an
    /// adaptation field to 188 bytes).
    fn ts(pid: u16, start: bool, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![0x47, (start as u8) << 6 | (pid >> 8) as u8, pid as u8];
        let stuffing = TS_PACKET - 4 - payload.len();
        if stuffing == 0 {
            p.push(0x10);
        } else {
            p.push(0x30);
            p.push((stuffing - 1) as u8);
            if stuffing > 1 {
                p.push(0);
                p.extend(std::iter::repeat_n(0xFF, stuffing - 2));
            }
        }
        p.extend_from_slice(payload);
        assert_eq!(p.len(), TS_PACKET);
        p
    }

    /// A table section with its pointer byte, and a dummy CRC.
    fn table(id: u8, body: &[u8]) -> Vec<u8> {
        let len = 5 + body.len() + 4;
        let mut s = vec![0, id, 0xB0 | (len >> 8) as u8, len as u8, 0, 1, 0xC1, 0, 0];
        s.extend_from_slice(body);
        s.extend([0; 4]);
        s
    }

    fn pes(data: &[u8]) -> Vec<u8> {
        let mut p = vec![0, 0, 1, 0xC0, 0, 0, 0x80, 0x80, 5, 0x21, 0, 1, 0, 1];
        p.extend_from_slice(data);
        p
    }

    #[test]
    fn transport_stream_audio_and_tags() {
        // PAT: program 1 at PID 0x1000. PMT: ADTS at 0x101, ID3 at 0x102.
        let pat = table(0, &[0, 1, 0xF0, 0x00]);
        let pmt = table(2, &[0xE1, 0x01, 0xF0, 0, 0x0F, 0xE1, 0x01, 0xF0, 0, 0x15, 0xE1, 0x02, 0xF0, 0]);
        let mut data = ts(0, true, &pat);
        data.extend(ts(0x1000, true, &pmt));
        data.extend(ts(0x102, true, &pes(&id3(&[(b"TIT2", "Live song")]))));
        data.extend(ts(0x101, true, &pes(b"first")));
        data.extend(ts(0x101, false, b"-second"));
        data.extend(ts(0x1FFF, false, b"null packet"));
        let piece = Demux::default().piece(&data).unwrap();
        assert_eq!(piece.audio, b"first-second");
        assert_eq!(piece.title.as_deref(), Some("Live song"));
    }
}
