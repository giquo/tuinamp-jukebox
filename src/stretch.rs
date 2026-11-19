//! Playback speed without changing the pitch (time-stretching), with
//! WSOLA: "waveform similarity overlap-add".
//!
//! Playing samples faster raises the pitch, like a record spun too fast.
//! To keep the pitch, the sound is cut into short overlapping pieces
//! (~46 ms) that are laid down again at the normal spacing, but taken from
//! further apart in the track (2× speed: every other piece's worth) or
//! closer together (0.5×: each part twice). Each piece keeps its own
//! pitch; only how much of the track goes by changes.
//!
//! Laid down blindly, the pieces' waves wouldn't line up where they
//! overlap, which sounds rough. So each piece is taken from wherever, within
//! ~11 ms of its ideal spot, its start looks most like how the previous one
//! goes on (the "waveform similarity"), and the overlaps are blended with a
//! bell-shaped window so the joins don't click.
//!
//! At 1× nothing is done to the samples, until the speed changes. After
//! that it keeps going through the stretcher (at 1× that's all but
//! inaudible) until the next seek or track.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::Duration,
};

use rodio::{ChannelCount, Sample, SampleRate, Source, source::SeekError};

/// The speed asked for, set from the UI and read on the audio thread.
pub struct Speed {
    /// f32 bits.
    speed: AtomicU32,
}

impl Speed {
    pub fn new() -> Self {
        Self { speed: AtomicU32::new(1.0f32.to_bits()) }
    }

    pub fn set(&self, speed: f32) {
        self.speed.store(speed.to_bits(), Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.speed.load(Ordering::Relaxed))
    }
}

/// Seconds into the track, as f64 bits, written by the audio thread.
#[derive(Default)]
pub struct Position(AtomicU64);

impl Position {
    pub fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    fn set(&self, secs: f64) {
        self.0.store(secs.to_bits(), Ordering::Relaxed);
    }
}

pub struct Stretch<S> {
    inner: S,
    speed: Arc<Speed>,
    position: Arc<Position>,
    channels: usize,
    rate: u32,
    /// Piece length, the hop between pieces in the output (half a piece,
    /// so two always overlap) and how far each may move to line up, in
    /// frames (a frame: one sample per channel).
    piece: usize,
    hop: usize,
    reach: usize,
    /// The bell-shaped window. With pieces half a piece apart, two of them
    /// always add up to 1.
    window: Vec<f32>,
    /// Through the stretcher (else: samples passed straight on).
    engaged: bool,
    /// Frames read from `inner`, counted from the track's start.
    read: u64,
    /// Input kept around (interleaved), from frame `in_start` on.
    input: Vec<f32>,
    in_start: u64,
    /// `inner` ran out after this many frames.
    end: Option<u64>,
    /// Where the next piece ideally comes from, and where the last one did.
    ideal: f64,
    prev: Option<u64>,
    /// Pieces added up; its first `hop` frames are done once a piece is in.
    acc: Vec<f32>,
    /// Output ready to hand out, and how much of it has been.
    out: Vec<f32>,
    out_at: usize,
    /// Frames of the track played so far, in its own time, and a sample
    /// counter for publishing it now and then.
    played: f64,
    counter: u32,
    /// Within a frame, when passing samples straight on.
    frame_pos: usize,
}

impl<S: Source> Stretch<S> {
    pub fn new(inner: S, speed: Arc<Speed>, position: Arc<Position>) -> Self {
        let channels = inner.channels().get() as usize;
        let rate = inner.sample_rate().get();
        // ~46 ms pieces, even, so half a piece is a whole number of frames.
        let piece = ((rate as f32 * 0.046) as usize).max(64) & !1;
        let hop = piece / 2;
        // Periodic Hann: overlapping by half, they sum to exactly 1.
        let window = (0..piece)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / piece as f32).cos())
            .collect();
        position.set(0.0);
        Self {
            inner,
            speed,
            position,
            channels,
            rate,
            piece,
            hop,
            reach: piece / 4,
            window,
            engaged: false,
            read: 0,
            input: Vec::new(),
            in_start: 0,
            end: None,
            ideal: 0.0,
            prev: None,
            acc: vec![0.0; piece * channels],
            out: Vec::new(),
            out_at: 0,
            played: 0.0,
            counter: 0,
            frame_pos: 0,
        }
    }

    /// Start stretching from where the input has got to.
    fn engage(&mut self) {
        self.engaged = true;
        self.input.clear();
        self.in_start = self.read;
        self.ideal = self.read as f64;
        self.prev = None;
        self.acc.fill(0.0);
        self.out.clear();
        self.out_at = 0;
    }

    /// Read from `inner` until frame `until` is in (or it runs out).
    fn fill(&mut self, until: u64) {
        while self.end.is_none() && self.in_start + (self.input.len() / self.channels) as u64 <= until {
            for c in 0..self.channels {
                match self.inner.next() {
                    Some(s) => self.input.push(s),
                    None => {
                        // A frame cut short: drop its first samples.
                        self.input.truncate(self.input.len() - c);
                        self.end = Some(self.read);
                        return;
                    }
                }
            }
            self.read += 1;
        }
    }

    /// Sample `c` of frame `f` (silence past the end, or before what's kept).
    fn at(&self, f: u64, c: usize) -> f32 {
        if f < self.in_start {
            return 0.0;
        }
        self.input.get((f - self.in_start) as usize * self.channels + c).copied().unwrap_or(0.0)
    }

    /// Frame `f`, its channels added up: what the lining up compares.
    fn mono(&self, f: u64) -> f32 {
        (0..self.channels).map(|c| self.at(f, c)).sum()
    }

    /// How alike the piece starting at `cand` is to `goal` (how the last
    /// piece goes on), comparing every `step`th frame of their overlap.
    /// Normalized, so a louder spot doesn't win just for being loud.
    fn likeness(&self, goal: u64, cand: u64, step: usize) -> f32 {
        let (mut xy, mut yy) = (0.0f32, 0.0f32);
        for i in (0..self.piece - self.hop).step_by(step) {
            let y = self.mono(cand + i as u64);
            xy += self.mono(goal + i as u64) * y;
            yy += y * y;
        }
        xy / (yy.sqrt() + 1e-6)
    }

    /// Where to take the next piece from: near `ideal`, where it best
    /// continues the last one. A coarse look, then a closer one around the
    /// best spot, so it's cheap enough for the audio thread.
    fn best_start(&self, ideal: u64) -> u64 {
        let Some(prev) = self.prev else { return ideal };
        let goal = prev + self.hop as u64;
        let lo = ideal.saturating_sub(self.reach as u64).max(self.in_start);
        let hi = ideal + self.reach as u64;
        let best_of = |range: &mut dyn Iterator<Item = u64>, step: usize| {
            range
                .map(|c| (c, self.likeness(goal, c, step)))
                .fold((ideal, f32::MIN), |b, x| if x.1 > b.1 { x } else { b })
                .0
        };
        let rough = best_of(&mut (lo..=hi).step_by(4), 8);
        best_of(&mut (rough.saturating_sub(3).max(lo)..=(rough + 3).min(hi)), 2)
    }

    /// Lay down the next piece and make `hop` frames of output. False once
    /// the input is used up.
    fn next_piece(&mut self) -> bool {
        let speed = self.speed.get().clamp(0.1, 4.0) as f64;
        let ideal = self.ideal.round() as u64;
        if self.end.is_some_and(|end| ideal >= end) {
            return false;
        }
        let need = ideal + (self.reach + self.piece) as u64;
        self.fill(need);
        let start = self.best_start(ideal);
        let ch = self.channels;
        for i in 0..self.piece {
            let w = self.window[i];
            for c in 0..ch {
                self.acc[i * ch + c] += self.at(start + i as u64, c) * w;
            }
        }
        // The first hop is complete: hand it out, and move the rest up.
        self.out.clear();
        self.out.extend_from_slice(&self.acc[..self.hop * ch]);
        self.out_at = 0;
        self.acc.copy_within(self.hop * ch.., 0);
        let len = self.acc.len();
        self.acc[len - self.hop * ch..].fill(0.0);
        self.prev = Some(start);
        self.ideal += self.hop as f64 * speed;
        // Forget input that no piece can come from any more.
        let keep = (start + self.hop as u64).min((self.ideal as u64).saturating_sub(self.reach as u64));
        if keep > self.in_start + 8192 {
            let drop = (keep - self.in_start) as usize;
            self.input.drain(..(drop * ch).min(self.input.len()));
            self.in_start = keep;
        }
        true
    }

    /// One frame of output done: `speed` frames of the track went by.
    fn count(&mut self, speed: f64) {
        self.played += speed;
        self.counter += 1;
        if self.counter >= 256 {
            self.counter = 0;
            self.position.set(self.played / self.rate as f64);
        }
    }
}

impl<S: Source> Iterator for Stretch<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if !self.engaged {
            // Only between frames, so the stretcher starts on one.
            if self.frame_pos == 0 && self.speed.get() != 1.0 {
                self.engage();
            } else {
                let s = self.inner.next()?;
                self.frame_pos += 1;
                if self.frame_pos == self.channels {
                    self.frame_pos = 0;
                    self.read += 1;
                    self.count(1.0);
                }
                return Some(s);
            }
        }
        if self.out_at >= self.out.len() && !self.next_piece() {
            return None;
        }
        let s = self.out[self.out_at];
        self.out_at += 1;
        if self.out_at.is_multiple_of(self.channels) {
            self.count(self.speed.get().clamp(0.1, 4.0) as f64);
        }
        Some(s)
    }
}

impl<S: Source> Source for Stretch<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.channels as u16).unwrap_or(self.inner.channels())
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.rate).unwrap_or(self.inner.sample_rate())
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)?;
        let frame = (pos.as_secs_f64() * self.rate as f64) as u64;
        self.read = frame;
        self.end = None;
        self.frame_pos = 0;
        self.played = frame as f64;
        self.position.set(pos.as_secs_f64());
        // Back to passing samples on at 1×; else start afresh from here.
        self.engaged = false;
        if self.speed.get() != 1.0 {
            self.engage();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    /// `secs` of a 440 Hz stereo sine at 44.1 kHz, stretched at `speed`.
    fn stretched(secs: f32, speed: f32) -> (Vec<f32>, Arc<Position>) {
        let rate = 44_100;
        let n = (secs * rate as f32) as usize;
        let samples: Vec<f32> = (0..n)
            .flat_map(|i| {
                let s = (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin() * 0.5;
                [s, s]
            })
            .collect();
        let src = SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(rate).unwrap(), samples);
        let sp = Arc::new(Speed::new());
        sp.set(speed);
        let pos = Arc::new(Position::default());
        (Stretch::new(src, sp, pos.clone()).collect(), pos)
    }

    #[test]
    fn one_x_passes_samples_through() {
        let (out, pos) = stretched(1.0, 1.0);
        assert_eq!(out.len(), 88_200);
        assert!((pos.get() - 1.0).abs() < 0.01);
    }

    #[test]
    fn speed_changes_the_length() {
        // 2×: about half as long; 0.5×: about twice. Within a piece or two.
        let (fast, pos) = stretched(2.0, 2.0);
        let secs = fast.len() as f32 / 88_200.0;
        assert!((secs - 1.0).abs() < 0.1, "{secs}");
        assert!((pos.get() - 2.0).abs() < 0.1, "{}", pos.get());
        let (slow, _) = stretched(1.0, 0.5);
        let secs = slow.len() as f32 / 88_200.0;
        assert!((secs - 2.0).abs() < 0.1, "{secs}");
    }

    #[test]
    fn pitch_stays() {
        // Count zero crossings in the middle: a 440 Hz sine crosses 880
        // times a second, at any speed.
        for speed in [0.5, 1.5, 2.0] {
            let (out, _) = stretched(2.0, speed);
            let left: Vec<f32> = out.iter().step_by(2).copied().collect();
            let mid = &left[left.len() / 4..left.len() / 4 + 22_050];
            let crossings = mid.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
            assert!((crossings as i32 - 440).abs() < 15, "{speed}×: {crossings}");
        }
    }
}
