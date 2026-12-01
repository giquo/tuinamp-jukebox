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
    /// `inner`'s next sample, read one early: only once a sample is read
    /// does a decoder tell the rate and channels it's in. So `inner`'s
    /// rate and channels are always those of `ahead`, what comes next.
    ahead: Option<Sample>,
    speed: Arc<Speed>,
    position: Arc<Position>,
    /// The rate and channels being played (see `retune`).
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
    /// `inner` ran out after this many frames, or (`switching`) changes
    /// its rate or channels there.
    end: Option<u64>,
    switching: bool,
    /// Where the next piece ideally comes from, and where the last one did.
    ideal: f64,
    prev: Option<u64>,
    /// Pieces added up; its first `hop` frames are done once a piece is in.
    acc: Vec<f32>,
    /// Output ready to hand out, and how much of it has been.
    out: Vec<f32>,
    out_at: usize,
    /// Seconds of the track played so far, in its own time, and a sample
    /// counter for publishing it now and then.
    played: f64,
    counter: u32,
    /// Within a frame, when passing samples straight on.
    frame_pos: usize,
}

impl<S: Source> Stretch<S> {
    pub fn new(mut inner: S, speed: Arc<Speed>, position: Arc<Position>) -> Self {
        let ahead = inner.next();
        position.set(0.0);
        let mut s = Self {
            inner,
            ahead,
            speed,
            position,
            channels: 0,
            rate: 0,
            piece: 0,
            hop: 0,
            reach: 0,
            window: Vec::new(),
            engaged: false,
            read: 0,
            input: Vec::new(),
            in_start: 0,
            end: None,
            switching: false,
            ideal: 0.0,
            prev: None,
            acc: Vec::new(),
            out: Vec::new(),
            out_at: 0,
            played: 0.0,
            counter: 0,
            frame_pos: 0,
        };
        s.retune();
        s
    }

    /// Whether what comes next is in another rate or channel count than
    /// what's being played. Only meaningful between frames.
    fn changed(&self) -> bool {
        self.inner.channels().get() as usize != self.channels || self.inner.sample_rate().get() != self.rate
    }

    /// Take on `inner`'s rate and channels (at the start, after a seek, or
    /// where a file changes them), sizing the pieces to them. Anything
    /// kept from before is dropped: it was in the old ones.
    fn retune(&mut self) {
        self.channels = self.inner.channels().get() as usize;
        self.rate = self.inner.sample_rate().get();
        // ~46 ms pieces, even, so half a piece is a whole number of frames.
        self.piece = ((self.rate as f32 * 0.046) as usize).max(64) & !1;
        self.hop = self.piece / 2;
        self.reach = self.piece / 4;
        // Periodic Hann: overlapping by half, they sum to exactly 1.
        let piece = self.piece;
        self.window = (0..piece)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / piece as f32).cos())
            .collect();
        self.acc = vec![0.0; piece * self.channels];
        self.engaged = false;
        self.end = None;
        self.switching = false;
        self.frame_pos = 0;
    }

    /// `inner`'s next sample.
    fn pull(&mut self) -> Option<Sample> {
        let s = self.ahead.take()?;
        self.ahead = self.inner.next();
        Some(s)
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

    /// Read from `inner` until frame `until` is in (or it runs out, or
    /// changes rate or channels).
    fn fill(&mut self, until: u64) {
        while self.end.is_none() && self.in_start + (self.input.len() / self.channels) as u64 <= until {
            if self.changed() && self.ahead.is_some() {
                self.end = Some(self.read);
                self.switching = true;
                return;
            }
            for c in 0..self.channels {
                match self.pull() {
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

    /// The input is used up (to its end, or to where it changes rate or
    /// channels): no more pieces.
    fn used_up(&self) -> bool {
        self.end.is_some_and(|end| self.ideal.round() as u64 >= end)
    }

    /// Stretching, the output handed out and the input used up up to
    /// where it changes rate or channels: what comes next is in the new.
    fn at_switch(&self) -> bool {
        self.engaged && self.switching && self.out_at >= self.out.len() && self.used_up()
    }

    /// Lay down the next piece and make `hop` frames of output. False once
    /// the input is used up.
    fn next_piece(&mut self) -> bool {
        let speed = self.speed.get().clamp(0.1, 4.0) as f64;
        if self.used_up() {
            return false;
        }
        let ideal = self.ideal.round() as u64;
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
        self.played += speed / self.rate as f64;
        self.counter += 1;
        if self.counter >= 256 {
            self.counter = 0;
            self.position.set(self.played);
        }
    }
}

impl<S: Source> Iterator for Stretch<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.at_switch() {
            // On in the new rate or channels, stretching again if need be.
            self.retune();
        }
        if !self.engaged {
            // Only between frames, so a change, or the stretcher, starts on one.
            if self.frame_pos == 0 && self.changed() && self.ahead.is_some() {
                self.retune();
            }
            if self.frame_pos == 0 && self.speed.get() != 1.0 {
                self.engage();
            } else {
                let s = self.pull()?;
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
            if self.switching {
                self.retune();
                return self.next();
            }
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
    /// Never None ("the same to the end"): rodio's mixer only looks at the
    /// rate and channels again at a span's end, and the track after this
    /// one, in the same player, may have others. Told None, it would play
    /// a 48 kHz file after a 44.1 kHz one as if it were 44.1: slow and low.
    fn current_span_len(&self) -> Option<usize> {
        if !self.engaged || self.at_switch() {
            // Samples go straight through (next): the decoder's own spans.
            return self.inner.current_span_len().or(Some(self.hop * self.channels));
        }
        // What's left of this piece's output, else the next piece's.
        match self.out.len() - self.out_at {
            0 => Some(self.hop * self.channels),
            left => Some(left),
        }
    }

    /// Passing samples straight on, `inner`'s: those of what comes next.
    fn channels(&self) -> ChannelCount {
        if !self.engaged || self.at_switch() {
            return self.inner.channels();
        }
        ChannelCount::new(self.channels as u16).unwrap_or(self.inner.channels())
    }

    fn sample_rate(&self) -> SampleRate {
        if !self.engaged || self.at_switch() {
            return self.inner.sample_rate();
        }
        SampleRate::new(self.rate).unwrap_or(self.inner.sample_rate())
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)?;
        self.ahead = self.inner.next();
        // Back to passing samples on at 1×; else start afresh from here.
        self.retune();
        self.read = (pos.as_secs_f64() * self.rate as f64) as u64;
        self.played = pos.as_secs_f64();
        self.position.set(pos.as_secs_f64());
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

    /// 440 Hz, `secs` at `rate` in `channels`, then the same in others,
    /// like a file that changes rate and channels partway. As rodio's
    /// decoder does, it tells the new ones only once their first sample
    /// is read.
    struct TwoParts {
        parts: [(u16, u32, Vec<f32>); 2],
        part: usize,
        at: usize,
    }

    impl TwoParts {
        fn new(a: (u16, u32), b: (u16, u32), secs: f32) -> Self {
            let make = |(ch, rate): (u16, u32)| {
                let n = (secs * rate as f32) as usize;
                let s = (0..n)
                    .flat_map(|i| {
                        let s = (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin() * 0.5;
                        std::iter::repeat_n(s, ch as usize)
                    })
                    .collect();
                (ch, rate, s)
            };
            Self { parts: [make(a), make(b)], part: 0, at: 0 }
        }
    }

    impl Iterator for TwoParts {
        type Item = Sample;
        fn next(&mut self) -> Option<Sample> {
            if self.at >= self.parts[self.part].2.len() {
                if self.part == 1 {
                    return None;
                }
                (self.part, self.at) = (1, 0);
            }
            self.at += 1;
            Some(self.parts[self.part].2[self.at - 1])
        }
    }

    impl Source for TwoParts {
        fn current_span_len(&self) -> Option<usize> {
            Some(self.parts[self.part].2.len() - self.at + 1)
        }
        fn channels(&self) -> ChannelCount {
            ChannelCount::new(self.parts[self.part].0).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            SampleRate::new(self.parts[self.part].1).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
        fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
            Err(SeekError::NotSupported { underlying_source: "test" })
        }
    }

    #[test]
    fn a_change_of_rate_and_channels_partway_keeps_the_pitch() {
        // 22.05 kHz mono, then 48 kHz stereo, 2 s each, through a player
        // into a 48 kHz mixer as when playing. Both parts are 440 Hz: 880
        // zero crossings a second, whatever the speed.
        for speed in [1.0, 1.5] {
            let (mixer, out) = rodio::mixer::mixer(ChannelCount::new(2).unwrap(), SampleRate::new(48_000).unwrap());
            let player = rodio::Player::connect_new(&mixer);
            let sp = Arc::new(Speed::new());
            sp.set(speed);
            let src = TwoParts::new((1, 22_050), (2, 48_000), 2.0);
            player.append(Stretch::new(src, sp, Arc::default()));
            player.play();
            let left: Vec<f32> = out.take(48_000 * 2 * 4).step_by(2).collect();
            // Each part plays for 2 s / speed: count over its middle half.
            let part = (2.0 / speed * 48_000.0) as usize;
            for (name, from) in [("first", part / 4), ("second", part + part / 4)] {
                let mid = &left[from..from + part / 2];
                let crossings = mid.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
                let per_sec = crossings as f32 / (mid.len() as f32 / 48_000.0);
                assert!((per_sec - 880.0).abs() < 15.0, "{speed}×, {name} part: {per_sec}");
            }
        }
    }
}
