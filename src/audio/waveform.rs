//! A track's waveform, for the seek bar, like SoundCloud's. Both channels
//! are kept (drawing combines them), so a stereo view stays possible.
//!
//! Computing one means decoding the whole file (a fraction of a second in
//! a release build), so it happens on a background thread, once: the
//! result is small (`BUCKETS` bytes per channel) and is cached in the
//! library database. The same pass works out the track's tempo (see
//! `tempo`), cached there too.
//!
//! Each bucket holds the loudness of its slice of the track: the RMS
//! ("root mean square", the average power, which follows how loud it
//! sounds better than the single highest sample does) of the loudest
//! 1024-frame block in it, scaled so the loudest bucket in the track is 255.

use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    thread,
};

use lofty::{prelude::*, tag::ItemKey};
use rodio::{Decoder, Source};

use super::tempo::Tempo;

/// Slices per channel. More than any seek bar is wide; drawing picks the
/// loudest of the buckets under each column.
pub const BUCKETS: usize = 512;
/// Frames per block, the unit RMS is measured over (~23 ms at 44.1 kHz).
const BLOCK: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Waveform {
    pub left: Vec<u8>,
    pub right: Vec<u8>,
}

impl Waveform {
    /// For the database: left, then right.
    pub fn to_bytes(&self) -> Vec<u8> {
        [self.left.as_slice(), self.right.as_slice()].concat()
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        (b.len() == 2 * BUCKETS).then(|| Self {
            left: b[..BUCKETS].to_vec(),
            right: b[BUCKETS..].to_vec(),
        })
    }

    /// Heights (0..=255) of `width` columns, left and right: the loudest
    /// bucket under each.
    pub fn columns(&self, width: usize) -> Vec<(u8, u8)> {
        (0..width)
            .map(|c| {
                let start = c * BUCKETS / width;
                let end = ((c + 1) * BUCKETS / width).max(start + 1);
                let max = |v: &[u8]| v[start..end].iter().copied().max().unwrap_or(0);
                (max(&self.left), max(&self.right))
            })
            .collect()
    }
}

/// What decoding a track tells.
pub struct Analysis {
    /// None if it wasn't asked for.
    pub waveform: Option<Waveform>,
    /// In BPM; None if it has no clear beat.
    pub tempo: Option<f32>,
}

/// Compute the waveform and the tempo of `path` on a background thread;
/// only the tempo, if there's a waveform already (`waveform` false).
pub fn spawn(path: PathBuf, waveform: bool) -> Receiver<Result<Analysis, String>> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _ = tx.send(compute(&path, waveform));
    });
    rx
}

/// The tempo in the file's tags, if it makes sense. Some programs left
/// the bitrate there: those are no use.
fn tagged_tempo(path: &Path) -> Option<f32> {
    let file = lofty::read_from_path(path).ok()?;
    let bitrate = file.properties().audio_bitrate();
    file.tags()
        .iter()
        .flat_map(|t| [t.get_string(ItemKey::Bpm), t.get_string(ItemKey::IntegerBpm)])
        .flatten()
        .find_map(|s| sensible_tempo(s, bitrate))
}

fn sensible_tempo(tag: &str, bitrate: Option<u32>) -> Option<f32> {
    let bpm: f32 = tag.trim().replace(',', ".").parse().ok()?;
    ((40.0..=250.0).contains(&bpm) && bitrate != Some(bpm as u32)).then_some(bpm)
}

fn compute(path: &Path, waveform: bool) -> Result<Analysis, String> {
    let tagged = tagged_tempo(path);
    if tagged.is_some() && !waveform {
        return Ok(Analysis { waveform: None, tempo: tagged });
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let mut builder = Decoder::builder()
        .with_data(BufReader::new(file))
        .with_byte_len(len)
        .with_seekable(true);
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        builder = builder.with_hint(ext);
    }
    let decoder = builder.build().map_err(|e| e.to_string())?;
    let channels = decoder.channels().get() as usize;
    let mut tempo = tagged.is_none().then(|| Tempo::new(decoder.sample_rate().get()));
    // All the channels of a frame, for the tempo.
    let mut mono = 0.0f32;

    // RMS of each block, per channel. A mono file's one channel is both
    // sides; past two channels (surround), the first two are left and right.
    let mut blocks: Vec<(f32, f32)> = Vec::new();
    let (mut sum_l, mut sum_r, mut frames) = (0.0f32, 0.0f32, 0usize);
    for (i, s) in decoder.enumerate() {
        match i % channels {
            0 => {
                sum_l += s * s;
                if channels == 1 {
                    sum_r += s * s;
                }
            }
            1 => sum_r += s * s,
            _ => {}
        }
        mono += s;
        if i % channels == channels - 1 {
            if let Some(t) = &mut tempo {
                t.push(mono / channels as f32);
            }
            mono = 0.0;
            frames += 1;
            if frames == BLOCK {
                blocks.push(((sum_l / BLOCK as f32).sqrt(), (sum_r / BLOCK as f32).sqrt()));
                (sum_l, sum_r, frames) = (0.0, 0.0, 0);
            }
        }
    }
    if frames > 0 {
        blocks.push((
            (sum_l / frames as f32).sqrt(),
            (sum_r / frames as f32).sqrt(),
        ));
    }
    if blocks.is_empty() {
        return Err("no audio in it".into());
    }
    Ok(Analysis {
        waveform: waveform.then(|| from_blocks(&blocks)),
        tempo: tagged.or_else(|| tempo?.bpm()),
    })
}

/// Group blocks into `BUCKETS`, keeping the loudest of each group, and
/// scale to 0..=255.
fn from_blocks(blocks: &[(f32, f32)]) -> Waveform {
    let n = blocks.len();
    let mut left = Vec::with_capacity(BUCKETS);
    let mut right = Vec::with_capacity(BUCKETS);
    for b in 0..BUCKETS {
        // `start` is always below `n`, so every group has a block.
        let start = b * n / BUCKETS;
        let end = ((b + 1) * n / BUCKETS).max(start + 1);
        let group = &blocks[start..end];
        left.push(group.iter().map(|g| g.0).fold(0.0, f32::max));
        right.push(group.iter().map(|g| g.1).fold(0.0, f32::max));
    }
    let loudest = left.iter().chain(&right).copied().fold(0.0, f32::max);
    let scale = |v: Vec<f32>| -> Vec<u8> {
        v.into_iter()
            .map(|x| {
                if loudest > 0.0 {
                    (x / loudest * 255.0).round() as u8
                } else {
                    0
                }
            })
            .collect()
    };
    Waveform {
        left: scale(left),
        right: scale(right),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_keep_the_loudest_and_scale() {
        // Fewer blocks than buckets: each block fills several buckets.
        let w = from_blocks(&[(0.5, 0.25), (1.0, 0.0)]);
        assert_eq!(w.left.len(), BUCKETS);
        assert_eq!(w.left[0], 128);
        assert_eq!(w.right[0], 64);
        assert_eq!(w.left[BUCKETS - 1], 255);
        assert_eq!(w.right[BUCKETS - 1], 0);
        // More blocks than buckets: the loudest of each group wins.
        let mut many = vec![(0.1, 0.1); BUCKETS * 3];
        many[4] = (0.8, 0.2);
        let w = from_blocks(&many);
        assert_eq!(w.left[1], 255);
        assert_eq!(w.left[0], 32);
    }

    #[test]
    fn tempo_tags_that_make_no_sense() {
        assert_eq!(sensible_tempo("128", Some(320)), Some(128.0));
        assert_eq!(sensible_tempo(" 93,5 ", None), Some(93.5));
        // The bitrate, not the tempo.
        assert_eq!(sensible_tempo("128", Some(128)), None);
        assert_eq!(sensible_tempo("320", Some(256)), None);
        assert_eq!(sensible_tempo("0", None), None);
        assert_eq!(sensible_tempo("fast", None), None);
    }

    #[test]
    fn columns_and_bytes() {
        let w = Waveform {
            left: (0..BUCKETS).map(|i| (i % 256) as u8).collect(),
            right: vec![7; BUCKETS],
        };
        assert_eq!(Waveform::from_bytes(&w.to_bytes()), Some(w.clone()));
        assert_eq!(Waveform::from_bytes(&[1, 2, 3]), None);
        let cols = w.columns(2);
        assert_eq!(cols, vec![(255, 7), (255, 7)]);
        assert_eq!(w.columns(BUCKETS)[3], (3, 7));
    }
}
