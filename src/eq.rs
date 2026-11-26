//! The equalizer: 10 bands an octave apart (31 Hz to 16 kHz) and a
//! preamp, each from -12 to +12 dB.
//!
//! Each band is a "peaking" filter (a biquad, from Robert Bristow-Johnson's
//! Audio EQ Cookbook): it lifts or cuts a bell-shaped stretch of
//! frequencies around its own, an octave wide, and leaves the rest alone.
//! The ten run one after the other on every channel.
//!
//! The UI sets the curve in `Params` (atomics, so the audio thread never
//! waits), and every source loaded passes through `Equalize`, which picks
//! a change up within ~1.5 ms. Turning it on or off blends between the
//! plain and the equalized sound over 20 ms, so it doesn't click. Off,
//! samples pass straight through untouched.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use rodio::{ChannelCount, Sample, SampleRate, Source, source::SeekError};

/// The bands' frequencies, in Hz.
pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

/// How far a band or the preamp goes up or down, in dB.
pub const MAX_DB: f32 = 12.0;

/// The bands' labels under the sliders.
pub const LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

/// The preamp and the ten bands, in dB.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Curve {
    pub preamp: f32,
    pub bands: [f32; 10],
}

impl Curve {
    pub const FLAT: Curve = Curve { preamp: 0.0, bands: [0.0; 10] };

    /// From the 11 numbers a preset is written as: the preamp, then the
    /// bands. Each is kept within ±`MAX_DB`; None if there aren't 11.
    pub fn from_values(values: &[f32]) -> Option<Curve> {
        let [preamp, bands @ ..] = values else { return None };
        let bands: [f32; 10] = bands.try_into().ok()?;
        let clamp = |v: f32| if v.is_finite() { v.clamp(-MAX_DB, MAX_DB) } else { 0.0 };
        Some(Curve { preamp: clamp(*preamp), bands: bands.map(clamp) })
    }

    /// The preamp, then the bands.
    pub fn values(&self) -> [f32; 11] {
        let mut v = [0.0; 11];
        v[0] = self.preamp;
        v[1..].copy_from_slice(&self.bands);
        v
    }
}

/// The presets that come with the app: an English name (translated when
/// shown) and the curve. Boosts come with a lower preamp, so the loudest
/// parts don't clip.
pub const PRESETS: [(&str, Curve); 12] = [
    (n!("Flat"), Curve::FLAT),
    (n!("Rock"), c(-4.0, [5.0, 4.0, 3.0, 1.0, -1.0, -1.0, 1.0, 3.0, 4.0, 5.0])),
    (n!("Pop"), c(-3.0, [-1.0, 1.0, 3.0, 4.0, 4.0, 2.0, 0.0, -1.0, -1.0, -1.0])),
    (n!("Jazz"), c(-2.0, [3.0, 2.0, 1.0, 2.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0])),
    (n!("Classical"), c(0.0, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -2.0, -3.0, -3.0, -5.0])),
    (n!("Dance"), c(-5.0, [6.0, 5.0, 3.0, 0.0, 0.0, -2.0, -2.0, 0.0, 3.0, 4.0])),
    (n!("Electronic"), c(-4.0, [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 1.0, 4.0, 5.0])),
    (n!("Bass boost"), c(-6.0, [7.0, 6.0, 5.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])),
    (n!("Treble boost"), c(-6.0, [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0, 6.0, 7.0])),
    (n!("Vocals"), c(-3.0, [-3.0, -2.0, -1.0, 1.0, 4.0, 4.0, 3.0, 1.0, 0.0, -2.0])),
    (n!("Loudness"), c(-5.0, [6.0, 4.0, 0.0, 0.0, -2.0, 0.0, -1.0, -2.0, 4.0, 5.0])),
    (n!("Soft"), c(0.0, [2.0, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0, 3.0])),
];

const fn c(preamp: f32, bands: [f32; 10]) -> Curve {
    Curve { preamp, bands }
}

/// What the UI sets and the audio thread reads.
pub struct Params {
    on: AtomicBool,
    /// f32 bits, in dB: the preamp, then the bands.
    values: [AtomicU32; 11],
    /// Bumped on every change, so `Equalize` knows to recompute.
    version: AtomicU32,
}

impl Params {
    pub fn new() -> Self {
        Self {
            on: AtomicBool::new(false),
            values: std::array::from_fn(|_| AtomicU32::new(0.0f32.to_bits())),
            version: AtomicU32::new(0),
        }
    }

    pub fn set(&self, on: bool, curve: &Curve) {
        for (a, v) in self.values.iter().zip(curve.values()) {
            a.store(v.to_bits(), Ordering::Relaxed);
        }
        self.on.store(on, Ordering::Relaxed);
        self.version.fetch_add(1, Ordering::Release);
    }

    fn curve(&self) -> Curve {
        let v: [f32; 11] = std::array::from_fn(|i| f32::from_bits(self.values[i].load(Ordering::Relaxed)));
        Curve::from_values(&v).unwrap_or_default()
    }
}

/// One peaking filter's coefficients, already divided by a0.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Biquad {
    /// A peak of `db` at `freq`, an octave wide, at `rate` samples a second.
    fn peaking(freq: f32, db: f32, rate: u32) -> Biquad {
        let a = 10f64.powf(db as f64 / 40.0);
        let w0 = std::f64::consts::TAU * freq as f64 / rate as f64;
        let (sin, cos) = w0.sin_cos();
        // One octave wide: Q = 1/(2 sinh(ln 2 / 2 · w0 / sin w0)).
        let alpha = sin * (std::f64::consts::LN_2 / 2.0 * w0 / sin).sinh();
        let a0 = 1.0 + alpha / a;
        Biquad {
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * cos / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

/// A filter's memory on one channel (transposed direct form II).
#[derive(Clone, Copy, Default)]
struct Memory {
    z1: f64,
    z2: f64,
}

impl Memory {
    fn run(&mut self, f: &Biquad, x: f64) -> f64 {
        let y = f.b0 * x + self.z1;
        self.z1 = f.b1 * x - f.a1 * y + self.z2;
        self.z2 = f.b2 * x - f.a2 * y;
        y
    }
}

/// Passes `inner`'s samples through the equalizer set in `Params`.
pub struct Equalize<S> {
    inner: S,
    params: Arc<Params>,
    /// The `Params` version the filters were made for (None: never yet).
    version: Option<u32>,
    on: bool,
    /// The bands below the rate's top.
    filters: Vec<Biquad>,
    /// Per channel, per filter in `filters`.
    memory: Vec<Memory>,
    preamp: f64,
    /// How much of the equalized sound goes out (0 to 1), ramped towards
    /// `on` a frame at a time.
    wet: f32,
    rate: u32,
    channels: usize,
    frame_pos: usize,
    frames: u32,
}

impl<S: Source> Equalize<S> {
    pub fn new(inner: S, params: Arc<Params>) -> Self {
        let on = params.on.load(Ordering::Relaxed);
        let mut e = Self {
            rate: inner.sample_rate().get(),
            channels: inner.channels().get() as usize,
            inner,
            params,
            version: None,
            on,
            filters: Vec::new(),
            memory: Vec::new(),
            preamp: 1.0,
            // A track that starts with it on starts equalized.
            wet: if on { 1.0 } else { 0.0 },
            frame_pos: 0,
            frames: 0,
        };
        e.check();
        e
    }

    /// Pick up a new curve, rate or channel count.
    fn check(&mut self) {
        let version = self.params.version.load(Ordering::Acquire);
        let rate = self.inner.sample_rate().get();
        let channels = self.inner.channels().get() as usize;
        if self.version == Some(version) && rate == self.rate && channels == self.channels {
            return;
        }
        let retuned = rate != self.rate || channels != self.channels;
        self.version = Some(version);
        self.rate = rate;
        self.channels = channels;
        let was_on = self.on;
        self.on = self.params.on.load(Ordering::Relaxed);
        let curve = self.params.curve();
        self.preamp = 10f64.powf(curve.preamp as f64 / 20.0);
        // Every band below the top of the rate (at 32 kHz, 16 kHz is the
        // very top: nothing to lift there). A band at 0 dB passes its
        // input through unchanged, but keeps its memory going, so moving
        // its slider later doesn't click.
        self.filters = BANDS
            .iter()
            .zip(&curve.bands)
            .filter(|&(&freq, _)| freq < rate as f32 * 0.45)
            .map(|(&freq, &db)| Biquad::peaking(freq, db, rate))
            .collect();
        if retuned || self.memory.len() != channels * self.filters.len() {
            self.memory = vec![Memory::default(); channels * self.filters.len()];
        } else if self.on && !was_on && self.wet <= 0.0 {
            // Off, the filters stood still: what they remember is from
            // long ago, and would come out as a thump.
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.memory.iter_mut().for_each(|m| *m = Memory::default());
        self.frame_pos = 0;
    }
}

impl<S: Source> Iterator for Equalize<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.frame_pos == 0 {
            self.frames = self.frames.wrapping_add(1);
            // Every 64 frames (~1.5 ms), or when the channels change.
            if self.frames.is_multiple_of(64) || self.inner.channels().get() as usize != self.channels {
                self.check();
            }
            let step = 1.0 / (self.rate as f32 * 0.02);
            self.wet = if self.on { (self.wet + step).min(1.0) } else { (self.wet - step).max(0.0) };
        }
        let x = self.inner.next()?;
        let ch = self.frame_pos;
        self.frame_pos += 1;
        if self.frame_pos >= self.channels {
            self.frame_pos = 0;
        }
        if self.wet <= 0.0 {
            return Some(x);
        }
        let n = self.filters.len();
        let mut y = x as f64 * self.preamp;
        let memory = &mut self.memory[ch * n..ch * n + n];
        for (m, f) in memory.iter_mut().zip(&self.filters) {
            y = m.run(f, y);
        }
        let y = y as f32;
        Some(if self.wet >= 1.0 { y } else { x + (y - x) * self.wet })
    }
}

impl<S: Source> Source for Equalize<S> {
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
        self.reset();
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    use std::num::NonZero;

    const RATE: u32 = 44100;

    fn sine(freq: f32, secs: f32) -> SamplesBuffer {
        let n = (RATE as f32 * secs) as usize;
        let samples: Vec<f32> =
            (0..n).map(|i| 0.25 * (std::f32::consts::TAU * freq * i as f32 / RATE as f32).sin()).collect();
        SamplesBuffer::new(NonZero::new(1).unwrap(), NonZero::new(RATE).unwrap(), samples)
    }

    /// The level (RMS) of the second half, after the filters settle.
    fn level(samples: &[f32]) -> f32 {
        let tail = &samples[samples.len() / 2..];
        (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt()
    }

    fn db(ratio: f32) -> f32 {
        20.0 * ratio.log10()
    }

    fn through(params: &Arc<Params>, freq: f32) -> f32 {
        let dry = level(&sine(freq, 1.0).collect::<Vec<_>>());
        let wet = level(&Equalize::new(sine(freq, 1.0), params.clone()).collect::<Vec<_>>());
        db(wet / dry)
    }

    #[test]
    fn off_is_untouched() {
        let params = Arc::new(Params::new());
        params.set(false, &PRESETS[1].1);
        let dry: Vec<f32> = sine(440.0, 0.2).collect();
        let out: Vec<f32> = Equalize::new(sine(440.0, 0.2), params).collect();
        assert_eq!(dry, out);
    }

    #[test]
    fn flat_is_unchanged() {
        let params = Arc::new(Params::new());
        params.set(true, &Curve::FLAT);
        assert!(through(&params, 1000.0).abs() < 0.01);
    }

    #[test]
    fn a_band_lifts_its_own_frequency() {
        let params = Arc::new(Params::new());
        let mut curve = Curve::FLAT;
        curve.bands[5] = 6.0; // 1 kHz
        params.set(true, &curve);
        assert!((through(&params, 1000.0) - 6.0).abs() < 0.3);
        // Three octaves off, almost nothing.
        assert!(through(&params, 125.0).abs() < 0.5);
        curve.bands[5] = -6.0;
        params.set(true, &curve);
        assert!((through(&params, 1000.0) + 6.0).abs() < 0.3);
    }

    #[test]
    fn the_lowest_band_works() {
        let params = Arc::new(Params::new());
        let mut curve = Curve::FLAT;
        curve.bands[0] = 12.0;
        params.set(true, &curve);
        assert!((through(&params, 31.0) - 12.0).abs() < 0.5);
    }

    #[test]
    fn the_preamp_scales() {
        let params = Arc::new(Params::new());
        params.set(true, &Curve { preamp: -6.0, bands: [0.0; 10] });
        assert!((through(&params, 440.0) + 6.0).abs() < 0.05);
    }

    #[test]
    fn values_round_trip_and_clamp() {
        let c = PRESETS[1].1;
        assert_eq!(Curve::from_values(&c.values()), Some(c));
        let wild = Curve::from_values(&[30.0, -30.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, f32::NAN]).unwrap();
        assert_eq!(wild.preamp, MAX_DB);
        assert_eq!(wild.bands[0], -MAX_DB);
        assert_eq!(wild.bands[9], 0.0);
        assert_eq!(Curve::from_values(&[0.0; 10]), None);
    }
}
