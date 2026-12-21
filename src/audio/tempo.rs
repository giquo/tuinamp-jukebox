//! A track's tempo in BPM (beats per minute), worked out from its sound.
//! It's fed while the waveform is made (see `waveform`), so the file is
//! decoded only once.
//!
//! How it works:
//! 1. ~86 times a second, an FFT of the newest ~23 ms, grouped into bands
//!    an equal musical distance apart. How much louder the bands got since
//!    the last one is the "onset strength": it jumps when a drum or a note
//!    starts. There are four of these, from bass to treble, so a kick
//!    isn't taken for a cymbal.
//! 2. The autocorrelation of each: how much it looks like itself
//!    some time later. Music with a beat looks like itself one beat later,
//!    and two, and three. It's taken over stretches of 16 s and averaged,
//!    so a tempo that drifts a little still shows.
//! 3. The beat length whose multiples match best wins, along with its half:
//!    a beat is felt over a faster pulse, which tells it from a length that
//!    fits the bars but cuts across the beats (2/3 of the beat, say, in
//!    music in threes). Half and double the tempo match nearly as well
//!    (people don't agree on them either), so tempos near 120 weigh more.
//! 4. The multiples up to 8 s away then give the decimals.

use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex};

/// The tempos looked for.
const MIN_BPM: f32 = 55.0;
const MAX_BPM: f32 = 205.0;
/// Where tempos weigh the most, and how many octaves away they've lost
/// about 40% of it.
const USUAL_BPM: f32 = 120.0;
const USUAL_WIDTH: f32 = 0.7;
/// Seconds of each stretch, and the longest time apart compared in it.
const STRETCH: f32 = 16.0;
const MAX_LAG: f32 = 8.0;
/// How well the beats must match (1 is perfect) to call it a beat.
const MIN_MATCH: f32 = 0.03;
/// Bands the spectrum is grouped into, and the frequencies they cover.
const BANDS: usize = 32;
/// Groups of bands whose onsets are followed apart.
const GROUPS: usize = 4;
const LOWEST_HZ: f32 = 40.0;
const HIGHEST_HZ: f32 = 10_000.0;

pub struct Tempo {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// The newest samples, up to a window of them.
    buf: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    /// First FFT bin of each band, and the end of the last.
    edges: Vec<usize>,
    /// Each band's loudness last time.
    levels: Vec<f32>,
    onsets: [Vec<f32>; GROUPS],
    /// Onset values a second.
    per_sec: f32,
}

impl Tempo {
    /// For mono samples at `rate`.
    pub fn new(rate: u32) -> Self {
        let rate = rate.max(8000) as f32;
        // The power of two nearest to 23 ms: 1024 at 44.1 kHz.
        let size = 1usize << (rate * 0.0232).log2().round() as u32;
        let window = (0..size)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
            .collect();
        let top = HIGHEST_HZ.min(rate / 2.0);
        let mut edges: Vec<usize> = (0..=BANDS)
            .map(|b| {
                let hz = LOWEST_HZ * (top / LOWEST_HZ).powf(b as f32 / BANDS as f32);
                ((hz / rate * size as f32).round() as usize).clamp(1, size / 2)
            })
            .collect();
        // The lowest bands are narrower than a bin: one each.
        edges.dedup();
        Self {
            fft: FftPlanner::new().plan_fft_forward(size),
            window,
            buf: Vec::with_capacity(size),
            spectrum: vec![Complex::default(); size],
            levels: vec![0.0; edges.len() - 1],
            edges,
            onsets: Default::default(),
            per_sec: rate / (size / 2) as f32,
        }
    }

    pub fn push(&mut self, sample: f32) {
        self.buf.push(sample);
        let size = self.window.len();
        if self.buf.len() < size {
            return;
        }
        for ((s, x), w) in self.spectrum.iter_mut().zip(&self.buf).zip(&self.window) {
            *s = Complex::new(x * w, 0.0);
        }
        // Windows overlap by half.
        self.buf.drain(..size / 2);
        self.fft.process(&mut self.spectrum);
        let bands = self.levels.len();
        let mut onset = [0.0; GROUPS];
        for (b, (level, edge)) in self.levels.iter_mut().zip(self.edges.windows(2)).enumerate() {
            let bins = &self.spectrum[edge[0]..edge[1]];
            let power = bins.iter().map(|c| c.norm_sqr()).sum::<f32>() / bins.len() as f32;
            // Like hearing: twice as loud is a step up, at any volume.
            let now = (1.0 + 100.0 * power.sqrt()).ln();
            onset[b * GROUPS / bands] += (now - *level).max(0.0);
            *level = now;
        }
        for (all, o) in self.onsets.iter_mut().zip(onset) {
            all.push(o);
        }
    }

    /// The tempo of all that was pushed; None if there's no clear beat (or
    /// it's too short to tell).
    pub fn bpm(&self) -> Option<f32> {
        self.estimate().filter(|&(_, m)| m >= MIN_MATCH).map(|(bpm, _)| bpm)
    }

    /// The likeliest tempo, and how well its beats match.
    fn estimate(&self) -> Option<(f32, f32)> {
        let same = self.autocorrelation()?;
        let period = |bpm: f32| 60.0 / bpm * self.per_sec;
        // Candidates 0.5% apart.
        let steps = ((MAX_BPM / MIN_BPM).ln() / 0.005) as usize;
        let score = |bpm: f32| {
            let p = period(bpm);
            [0.5, 1.0, 2.0, 3.0, 4.0].iter().map(|k| at(&same, p * k)).sum::<f32>() / 5.0
        };
        let weight = |bpm: f32| (-0.5 * ((bpm / USUAL_BPM).log2() / USUAL_WIDTH).powi(2)).exp();
        let best = (0..=steps)
            .map(|i| MIN_BPM * (i as f32 * 0.005).exp())
            .max_by(|&a, &b| (score(a) * weight(a)).total_cmp(&(score(b) * weight(b))))?;
        // The decimals: 1.5% around it in steps of 0.02%, by every
        // multiple there is.
        let fine = |bpm: f32| {
            let p = period(bpm);
            let n = ((same.len() - 1) as f32 / p) as usize;
            (1..=n).map(|k| at(&same, p * k as f32)).sum::<f32>()
        };
        let bpm = (-75..=75)
            .map(|i| best * (1.0 + i as f32 * 0.0002))
            .max_by(|&a, &b| fine(a).total_cmp(&fine(b)))?;
        Some((bpm, score(bpm)))
    }

    /// How much the onsets look like themselves 0, 1, 2… values later
    /// (1 is the same, 0 is nothing alike), averaged over the stretches.
    fn autocorrelation(&self) -> Option<Vec<f32>> {
        let len = (STRETCH * self.per_sec) as usize;
        let lags = (MAX_LAG * self.per_sec) as usize;
        let mut sum = vec![0.0f32; lags + 1];
        let mut total = 0.0;
        for onsets in &self.onsets {
            for stretch in onsets.windows(len).step_by(len / 2) {
                let x = flatten(stretch, self.per_sec as usize / 2);
                let power = x.iter().map(|v| v * v).sum::<f32>() / len as f32;
                // Silence says nothing.
                if power < 1e-2 {
                    continue;
                }
                // The groups with more going on count more, but not by as
                // much as they're stronger.
                let weight = power.sqrt();
                for (lag, s) in sum.iter_mut().enumerate() {
                    let n = len - lag;
                    let dot: f32 = x[..n].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum();
                    *s += weight * dot / n as f32 / power;
                }
                total += weight;
            }
        }
        (total > 0.0).then(|| sum.into_iter().map(|s| s / total).collect())
    }
}

/// `x` less its average over `half` values each side, so a loud part
/// doesn't count more, and then less its mean.
fn flatten(x: &[f32], half: usize) -> Vec<f32> {
    let mut sums = vec![0.0f32];
    for v in x {
        sums.push(sums[sums.len() - 1] + v);
    }
    let mut out: Vec<f32> = (0..x.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(x.len()));
            (x[i] - (sums[b] - sums[a]) / (b - a) as f32).max(0.0)
        })
        .collect();
    let mean = out.iter().sum::<f32>() / out.len() as f32;
    out.iter_mut().for_each(|v| *v -= mean);
    out
}

/// `v` at a position between two of its values (0 past the end).
fn at(v: &[f32], pos: f32) -> f32 {
    let i = pos as usize;
    match (v.get(i), v.get(i + 1)) {
        (Some(a), Some(b)) => a + (b - a) * (pos - i as f32),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kick and a snare, one each beat, for 40 s.
    fn drums(bpm: f32, rate: u32) -> Tempo {
        let mut t = Tempo::new(rate);
        let beat = 60.0 / bpm * rate as f32;
        let mut noise = 1u32;
        for i in 0..rate * 40 {
            let n = (i as f32 / beat) as u32;
            let since = (i as f32 - n as f32 * beat) / rate as f32;
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = noise as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let sound = if n.is_multiple_of(2) { (since * 60.0 * std::f32::consts::TAU).sin() } else { hiss };
            t.push(sound * (-since * 30.0).exp() * 0.5 + hiss * 0.005);
        }
        t
    }

    #[test]
    fn finds_the_tempo() {
        // Near the usual tempos: farther off, half or double may win.
        for (bpm, rate) in [(93.5, 44_100), (120.0, 22_050), (128.0, 48_000), (132.0, 96_000)] {
            let found = drums(bpm, rate).bpm().unwrap();
            assert!((found - bpm).abs() < 0.5, "{bpm} at {rate} Hz: {found}");
        }
    }

    #[test]
    fn no_beat_no_tempo() {
        // Silence, noise, and too short to tell.
        let mut silence = Tempo::new(44_100);
        let mut noise = Tempo::new(44_100);
        let mut short = Tempo::new(44_100);
        let mut x = 1u32;
        for i in 0..44_100 * 40 {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            silence.push(0.0);
            noise.push(x as f32 / u32::MAX as f32 - 0.5);
            if i < 44_100 * 5 {
                short.push(x as f32 / u32::MAX as f32 - 0.5);
            }
        }
        assert_eq!(silence.bpm(), None);
        assert_eq!(noise.bpm(), None);
        assert_eq!(short.bpm(), None);
    }
}
