//! The spectrum analyzer: turns the last few thousand audio samples into
//! bar heights, one bar per terminal column.
//!
//! How it works, once per frame:
//! 1. Take the newest `FFT_SIZE` samples (~46 ms of audio at 44.1 kHz).
//! 2. Multiply them by a Hann window, a bell curve that fades the edges to
//!    zero. Without it, the hard cut at both ends shows up as fake energy
//!    smeared over every frequency.
//! 3. Run an FFT (Fast Fourier Transform). It answers "how much of each
//!    frequency is in this snippet?": `FFT_SIZE / 2` evenly spaced
//!    frequency "bins" from 0 Hz to half the sample rate.
//! 4. Group the bins into bars on a *logarithmic* scale. Hearing works in
//!    octaves (doubling the frequency), so 40→80 Hz deserves as much room as
//!    8→16 kHz. Even spacing would give bass a sliver and treble most bars.
//! 5. Convert to decibels (also how hearing works) and scale to 0..1.
//! 6. Smooth over time: bars jump up instantly but fall slowly, like
//!    Winamp's, so they read as motion instead of flicker.

use std::{sync::Arc, time::Instant};

use rustfft::{Fft, FftPlanner, num_complex::Complex};

/// Samples per FFT. A power of two keeps the FFT fast. Bigger means finer
/// bass resolution but slower reaction; 2048 is the usual compromise.
pub const FFT_SIZE: usize = 2048;

/// Frequency range shown. Below 40 Hz is mostly rumble; above 16 kHz is
/// mostly empty (and missing entirely from many MP3s).
pub const F_MIN: f32 = 40.0;
pub const F_MAX: f32 = 16_000.0;

/// Loudness range mapped to empty..full bars.
const DB_FLOOR: f32 = -70.0;
const DB_CEIL: f32 = -10.0;

/// Music has less energy the higher you go (about 3 dB less per octave),
/// so without a boost the right side of the analyzer would barely move.
const TILT_DB_PER_OCTAVE: f32 = 3.0;

/// How fast bars fall, in full heights per second.
const FALL_PER_SEC: f32 = 1.2;

pub struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex<f32>>,
    /// Current (smoothed) bar heights, 0..1.
    bars: Vec<f32>,
    last: Instant,
}

impl Analyzer {
    pub fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                let x = i as f32 / (FFT_SIZE - 1) as f32;
                0.5 - 0.5 * (std::f32::consts::TAU * x).cos()
            })
            .collect();
        Self {
            fft,
            window,
            buf: vec![Complex::default(); FFT_SIZE],
            bars: Vec::new(),
            last: Instant::now(),
        }
    }

    /// Feed the newest mono `samples` (any amount; only the last `FFT_SIZE`
    /// are used, fewer are padded with silence) and get `n` bar heights
    /// back. With no samples (paused, stopped), the bars fall to zero.
    pub fn update(&mut self, samples: &[f32], sample_rate: u32, n: usize) -> &[f32] {
        let dt = self.last.elapsed().as_secs_f32().min(0.25);
        self.last = Instant::now();
        self.bars.resize(n, 0.0);

        let targets = if samples.is_empty() || sample_rate == 0 {
            vec![0.0; n]
        } else {
            self.measure(samples, sample_rate, n)
        };

        for (bar, target) in self.bars.iter_mut().zip(targets) {
            *bar = if target > *bar {
                target
            } else {
                (*bar - FALL_PER_SEC * dt).max(target)
            };
        }
        &self.bars
    }

    /// Steps 1–5: unsmoothed bar heights for this snippet.
    fn measure(&mut self, samples: &[f32], sample_rate: u32, n: usize) -> Vec<f32> {
        // 1 + 2: newest samples, right-aligned, windowed.
        let recent = &samples[samples.len().saturating_sub(FFT_SIZE)..];
        let pad = FFT_SIZE - recent.len();
        for (i, c) in self.buf.iter_mut().enumerate() {
            let s = if i < pad { 0.0 } else { recent[i - pad] };
            *c = Complex::new(s * self.window[i], 0.0);
        }
        // 3: the FFT, in place.
        self.fft.process(&mut self.buf);

        // Bin k is the frequency k * sample_rate / FFT_SIZE. Scaling by
        // 4 / FFT_SIZE (2 for the window's average of 0.5, 2 for the
        // positive half) makes a full-volume sine wave come out as 1.0.
        let bins = FFT_SIZE / 2;
        let hz_per_bin = sample_rate as f32 / FFT_SIZE as f32;
        let scale = 4.0 / FFT_SIZE as f32;
        let f_max = F_MAX.min(sample_rate as f32 / 2.0);
        let octaves = (f_max / F_MIN).log2();

        (0..n)
            .map(|i| {
                // 4: this bar covers [lo, hi) Hz on a log scale.
                let lo = F_MIN * 2f32.powf(octaves * i as f32 / n as f32);
                let hi = F_MIN * 2f32.powf(octaves * (i + 1) as f32 / n as f32);
                let k_lo = ((lo / hz_per_bin) as usize).clamp(1, bins - 1);
                let k_hi = ((hi / hz_per_bin).ceil() as usize).clamp(k_lo + 1, bins);
                // Narrow bass bars may share one bin; wide treble bars span
                // dozens. Taking the loudest keeps both readable.
                let mag = self.buf[k_lo..k_hi]
                    .iter()
                    .map(|c| c.norm())
                    .fold(0.0, f32::max)
                    * scale;
                // 5: decibels, boosted toward the treble, scaled to 0..1.
                let center = (lo * hi).sqrt();
                let db =
                    20.0 * (mag + 1e-9).log10() + TILT_DB_PER_OCTAVE * (center / 1000.0).log2();
                ((db - DB_FLOOR) / (DB_CEIL - DB_FLOOR)).clamp(0.0, 1.0)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, amp: f32) -> Vec<f32> {
        (0..FFT_SIZE)
            .map(|i| amp * (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    /// Index of the tallest bar.
    fn peak(bars: &[f32]) -> usize {
        (0..bars.len())
            .max_by(|&a, &b| bars[a].total_cmp(&bars[b]))
            .unwrap()
    }

    #[test]
    fn a_tone_lights_up_the_right_bar() {
        let mut a = Analyzer::new();
        let n = 40;
        // 40 Hz → 16 kHz is ~8.6 octaves over 40 bars, so 1 kHz (4.6
        // octaves up) should land around bar 21 and 100 Hz near bar 6.
        let bars = a.update(&sine(1000.0, 44_100, 0.5), 44_100, n).to_vec();
        assert!((20..=22).contains(&peak(&bars)), "peak at {}", peak(&bars));
        let bars = a.update(&sine(100.0, 44_100, 0.5), 44_100, n).to_vec();
        // The 1 kHz bar is still falling, so look at the low half only.
        assert!((4..=7).contains(&peak(&bars[..15])));
    }

    #[test]
    fn silence_and_no_input_fall_to_zero() {
        let mut a = Analyzer::new();
        a.update(&sine(1000.0, 44_100, 0.5), 44_100, 20);
        assert!(a.bars.iter().any(|&b| b > 0.5));
        // Pretend a second passes with nothing playing (4 frames of 0.25 s,
        // the longest step `update` allows).
        for _ in 0..4 {
            a.last -= std::time::Duration::from_millis(250);
            a.update(&[], 44_100, 20);
        }
        assert!(a.bars.iter().all(|&b| b == 0.0));
    }

    #[test]
    fn bar_count_follows_the_width() {
        let mut a = Analyzer::new();
        assert_eq!(a.update(&[], 44_100, 10).len(), 10);
        assert_eq!(a.update(&[], 44_100, 3).len(), 3);
    }
}
