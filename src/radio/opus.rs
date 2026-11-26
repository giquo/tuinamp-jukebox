//! Opus stations: Ogg pages, decoded with opus-pure.
//!
//! An Ogg stream is pages ("OggS", a header, then a table of segment
//! lengths and the segments); packets are made of segments, a segment
//! under 255 bytes ending one. A station's stream is a chain: Icecast
//! starts a new one (a new serial number, its own `OpusHead` and
//! `OpusTags`) for every song, which is where the song title comes from.
//! So this reads the pages itself rather than with opus-pure's reader,
//! which takes one file of one stream.

use std::io::{self, Read};

use opus_pure::{MAX_PACKET_SAMPLES, OpusDecoder};

use super::stream::Sink;

/// Opus always decodes at 48 kHz; any stream decodes to two channels.
const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// Undecodable packets in a row before giving up on the station.
const MAX_BAD_PACKETS: u32 = 50;

/// One page's worth, as far as we need it.
struct Page {
    /// Continues a packet from the page before.
    continued: bool,
    /// The segments' lengths, then the segments.
    lacing: Vec<u8>,
    data: Vec<u8>,
}

/// The next page of `r`, after skipping anything before its "OggS".
/// `None` at the end of the stream.
fn next_page(r: &mut impl Read) -> io::Result<Option<Page>> {
    let mut magic = [0u8; 4];
    if !read_all(r, &mut magic)? {
        return Ok(None);
    }
    // Lost the pages (a cut in the stream): slide a byte at a time.
    while &magic != b"OggS" {
        magic.copy_within(1.., 0);
        if !read_all(r, &mut magic[3..])? {
            return Ok(None);
        }
    }
    // Version, flags, granule (8), serial (4), page number (4), CRC (4),
    // segment count.
    let mut head = [0u8; 23];
    if !read_all(r, &mut head)? {
        return Ok(None);
    }
    let mut lacing = vec![0u8; head[22] as usize];
    if !read_all(r, &mut lacing)? {
        return Ok(None);
    }
    let mut data = vec![0u8; lacing.iter().map(|&l| l as usize).sum()];
    if !read_all(r, &mut data)? {
        return Ok(None);
    }
    Ok(Some(Page {
        continued: head[1] & 1 != 0,
        lacing,
        data,
    }))
}

/// `read_exact`, but false (not an error) at the end of the stream.
fn read_all(r: &mut impl Read, buf: &mut [u8]) -> io::Result<bool> {
    match r.read_exact(buf) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(e),
    }
}

/// What a chain's `OpusHead` says we need to know.
struct Head {
    channels: u8,
    /// Samples (at 48 kHz) to drop from the start of the chain: the
    /// encoder's delay.
    pre_skip: usize,
    /// Output gain, as a factor.
    gain: f32,
}

fn parse_head(p: &[u8]) -> Option<Head> {
    if p.len() < 19 || !p.starts_with(b"OpusHead") {
        return None;
    }
    let gain_q8 = i16::from_le_bytes([p[16], p[17]]);
    Some(Head {
        channels: p[9],
        pre_skip: u16::from_le_bytes([p[10], p[11]]) as usize,
        gain: 10f32.powf(gain_q8 as f32 / 256.0 / 20.0),
    })
}

/// "Artist - Title" from an `OpusTags` packet (Vorbis comments), or the
/// title alone. None if it has neither.
fn parse_title(p: &[u8]) -> Option<String> {
    let mut rest = p.strip_prefix(b"OpusTags")?;
    let mut take = |n: usize| -> Option<&[u8]> {
        let (a, b) = rest.split_at_checked(n)?;
        rest = b;
        Some(a)
    };
    let u32_at = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let vendor = u32_at(take(4)?);
    take(vendor)?;
    let count = u32_at(take(4)?);
    let (mut artist, mut title) = (None, None);
    for _ in 0..count.min(1000) {
        let len = u32_at(take(4)?);
        let field = String::from_utf8_lossy(take(len)?).into_owned();
        let Some((key, value)) = field.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.to_ascii_uppercase().as_str() {
            "ARTIST" => artist = Some(value.to_string()),
            "TITLE" => title = Some(value.to_string()),
            _ => {}
        }
    }
    match (artist, title) {
        (Some(a), Some(t)) => Some(format!("{a} - {t}")),
        (a, t) => t.or(a),
    }
}

/// Decode an Ogg Opus stream from `r` into `sink` until it ends.
pub fn decode(r: &mut impl Read, sink: &mut Sink) -> Result<(), String> {
    sink.set_codec("Opus");
    let lost = |e: io::Error| t!("Connection lost: {e}", e = e);
    let mut decoder: Option<(OpusDecoder, Head)> = None;
    let mut packet = Vec::new();
    let mut pcm = vec![0f32; MAX_PACKET_SAMPLES * CHANNELS];
    let mut bad = 0;
    while let Some(page) = next_page(r).map_err(lost)? {
        if !page.continued {
            packet.clear(); // the end of a packet that never came
        }
        let mut at = 0;
        for &len in &page.lacing {
            packet.extend_from_slice(&page.data[at..at + len as usize]);
            at += len as usize;
            if len == 255 {
                continue; // the packet goes on
            }
            if let Some(head) = parse_head(&packet) {
                if head.channels > 2 {
                    return Err(t!("Opus with more than two channels isn't supported").into());
                }
                let d = OpusDecoder::new(RATE as i32, CHANNELS)
                    .map_err(|e| t!("Can't play {what}: {e}", what = "Opus", e = e))?;
                decoder = Some((d, head));
            } else if packet.starts_with(b"OpusTags") {
                if let Some(title) = parse_title(&packet) {
                    sink.set_title(Some(title));
                }
            } else if let Some((d, head)) = decoder.as_mut() {
                match d.decode(&packet, MAX_PACKET_SAMPLES, &mut pcm) {
                    Ok(n) => {
                        bad = 0;
                        let skip = head.pre_skip.min(n);
                        head.pre_skip -= skip;
                        let out = &mut pcm[skip * CHANNELS..n * CHANNELS];
                        if head.gain != 1.0 {
                            out.iter_mut().for_each(|s| *s *= head.gain);
                        }
                        if !sink.push(CHANNELS as u16, RATE, out)? {
                            return Ok(());
                        }
                    }
                    Err(e) => {
                        bad += 1;
                        if bad > MAX_BAD_PACKETS {
                            return Err(t!("Can't play {what}: {e}", what = "Opus", e = e));
                        }
                    }
                }
            }
            packet.clear();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An Ogg page with these packets (each under 255 bytes).
    fn page(packets: &[&[u8]], continued: bool) -> Vec<u8> {
        let mut p = b"OggS".to_vec();
        p.push(0);
        p.push(continued as u8);
        p.extend([0u8; 20]); // granule, serial, page number, CRC
        p.push(packets.len() as u8);
        p.extend(packets.iter().map(|k| k.len() as u8));
        for k in packets {
            p.extend_from_slice(k);
        }
        p
    }

    fn tags(fields: &[&str]) -> Vec<u8> {
        let mut t = b"OpusTags".to_vec();
        t.extend(3u32.to_le_bytes());
        t.extend(b"enc");
        t.extend((fields.len() as u32).to_le_bytes());
        for f in fields {
            t.extend((f.len() as u32).to_le_bytes());
            t.extend(f.as_bytes());
        }
        t
    }

    #[test]
    fn pages_after_junk() {
        let mut data = b"xx".to_vec();
        data.extend(page(&[b"one", b"two"], false));
        data.extend(page(&[b"three"], true));
        let mut r = &data[..];
        let first = next_page(&mut r).unwrap().unwrap();
        assert_eq!(first.lacing, vec![3, 3]);
        assert_eq!(first.data, b"onetwo");
        let second = next_page(&mut r).unwrap().unwrap();
        assert!(second.continued);
        assert!(next_page(&mut r).unwrap().is_none());
    }

    #[test]
    fn head_and_titles() {
        let mut head = b"OpusHead".to_vec();
        head.extend([1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
        let h = parse_head(&head).unwrap();
        assert_eq!((h.channels, h.pre_skip, h.gain), (2, 312, 1.0));
        assert_eq!(
            parse_title(&tags(&["title=Song", "ARTIST=Band"])).as_deref(),
            Some("Band - Song")
        );
        assert_eq!(parse_title(&tags(&["TITLE=Only"])).as_deref(), Some("Only"));
        assert_eq!(parse_title(&tags(&["ENCODER=x", "TITLE="])), None);
        assert_eq!(parse_title(b"OpusTags\xff\xff"), None);
    }
}
