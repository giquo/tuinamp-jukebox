//! AAC stations: ADTS frames, decoded with rusty_aac.
//!
//! Symphonia decodes only AAC's core, so HE-AAC ("AAC+", most AAC
//! stations under 64 kbps) came out at half the sample rate: the top
//! octave missing, and HE-AAC v2 in mono. rusty_aac does the whole thing:
//! SBR, which rebuilds the top from the core, and Parametric Stereo.
//!
//! An ADTS stream is frames one after another, each with a 7-byte header
//! (9 with a checksum) that starts with 12 set bits and says how long the
//! frame is. Junk between frames (a station's ID3 tag, a cut on
//! connecting) is skipped by looking for the next header.

use std::io::Read;

use rusty_aac::{AacDecoder, AdtsHeader, Error, parse_adts};

use super::stream::Sink;

/// Undecodable frames in a row before giving up on the station.
const MAX_BAD_FRAMES: u32 = 50;

/// An ADTS header at `data[0..]`, if it looks like one.
fn header(data: &[u8]) -> Option<AdtsHeader> {
    // Sync (12 bits), then layer 00: MP3 frames have the same sync with
    // another layer.
    if data.len() < 7 || data[0] != 0xFF || data[1] & 0xF6 != 0xF0 {
        return None;
    }
    parse_adts(data)
        .ok()
        .filter(|h| h.frame_length > h.header_len && h.sample_rate > 0)
}

/// Where ADTS frames start in `head`, the start of a stream: the first
/// header followed by another one where it says the next frame is. With
/// `likely` (the station says it's AAC), a header whose next one is past
/// what's here will do.
pub fn adts_start(head: &[u8], likely: bool) -> Option<usize> {
    (0..head.len().saturating_sub(7)).find(|&i| {
        let Some(h) = header(&head[i..]) else {
            return false;
        };
        let next = i + h.frame_length;
        if next + 7 > head.len() {
            return likely;
        }
        header(&head[next..]).is_some_and(|n| n.sample_rate == h.sample_rate)
    })
}

/// Decode ADTS frames from `r` into `sink` until the stream ends.
pub fn decode(r: &mut impl Read, sink: &mut Sink) -> Result<(), String> {
    let mut decoder = AacDecoder::new();
    let mut buf = Vec::with_capacity(32 * 1024);
    let mut pos = 0;
    let mut bad = 0;
    let mut named = false;
    loop {
        if !fill(r, &mut buf, &mut pos, 9)? {
            return Ok(());
        }
        let Some(h) = header(&buf[pos..]) else {
            pos += 1;
            continue;
        };
        if !fill(r, &mut buf, &mut pos, h.frame_length)? {
            return Ok(());
        }
        match decoder.decode(&buf[pos..pos + h.frame_length], None) {
            Ok(frame) => {
                bad = 0;
                if !named {
                    named = true;
                    sink.set_codec(codec_name(&h, frame.sample_rate, frame.channels));
                }
                if !sink.push(frame.channels, frame.sample_rate, &frame.samples)? {
                    return Ok(());
                }
                pos += h.frame_length;
            }
            Err(Error::Again) => pos += h.frame_length,
            Err(e) => {
                // A false header in the middle of a frame, or a damaged
                // frame: look for the next header from the next byte.
                bad += 1;
                if bad > MAX_BAD_FRAMES {
                    return Err(t!("Can't play {what}: {e}", what = "AAC", e = e));
                }
                pos += 1;
            }
        }
    }
}

/// Make sure `buf[pos..]` holds at least `n` bytes, reading more as
/// needed. False if the stream ends first.
fn fill(r: &mut impl Read, buf: &mut Vec<u8>, pos: &mut usize, n: usize) -> Result<bool, String> {
    if *pos > 16 * 1024 {
        buf.drain(..*pos);
        *pos = 0;
    }
    let mut chunk = [0u8; 4096];
    while buf.len() - *pos < n {
        let got = r
            .read(&mut chunk)
            .map_err(|e| t!("Connection lost: {e}", e = e))?;
        if got == 0 {
            return Ok(false);
        }
        buf.extend_from_slice(&chunk[..got]);
    }
    Ok(true)
}

/// "HE-AAC" when SBR doubled the header's rate, "HE-AAC v2" when
/// Parametric Stereo also made two channels of one.
fn codec_name(h: &AdtsHeader, rate: u32, channels: u16) -> &'static str {
    match (rate > h.sample_rate, channels > h.channels) {
        (_, true) => "HE-AAC v2",
        (true, false) => "HE-AAC",
        _ => "AAC",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ADTS header for a frame of `len` bytes: AAC-LC, 44.1 kHz, stereo.
    fn adts(len: usize) -> Vec<u8> {
        let mut f = rusty_aac::write_adts_header(&AdtsHeader {
            object_type: 2,
            sample_rate: 44100,
            channels: 2,
            frame_length: len,
            header_len: 7,
        })
        .to_vec();
        f.resize(len, 0);
        f
    }

    #[test]
    fn finds_frames_and_not_mp3() {
        let mut data = b"junk".to_vec();
        data.extend(adts(100));
        data.extend(adts(120));
        assert_eq!(adts_start(&data, false), Some(4));
        // One frame and the stream cut: only if the station says AAC.
        let one = adts(100);
        assert_eq!(adts_start(&one[..50], false), None);
        assert_eq!(adts_start(&one[..50], true), Some(0));
        // MPEG-1 layer III frames have the same sync, another layer.
        let mut mp3 = vec![0xFF, 0xFB, 0x90, 0x00];
        mp3.resize(417, 0);
        let two = [mp3.clone(), mp3].concat();
        assert_eq!(adts_start(&two, true), None);
    }

    #[test]
    fn codec_names() {
        let h = header(&adts(100)).unwrap();
        assert_eq!(codec_name(&h, 44100, 2), "AAC");
        let core = AdtsHeader { sample_rate: 22050, ..h };
        assert_eq!(codec_name(&core, 44100, 2), "HE-AAC");
        let mono = AdtsHeader { channels: 1, ..core };
        assert_eq!(codec_name(&mono, 44100, 2), "HE-AAC v2");
    }
}
