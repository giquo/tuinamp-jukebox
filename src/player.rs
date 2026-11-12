//! Audio output: a thin wrapper around `rodio`.
//!
//! rodio does the hard parts. Symphonia (a pure-Rust decoder) turns
//! FLAC/MP3/AAC/Vorbis/WAV/... into samples, and `cpal` hands them to the
//! sound system (PipeWire/PulseAudio/ALSA on Linux). On Android (Termux)
//! we talk to AAudio ourselves instead, see `android`. Playback runs on
//! rodio's own audio thread, so the UI never has to feed it: we just say
//! "load this file", "pause", "seek", and read the position back.
//!
//! This module only knows about one file (or radio stream, see
//! `radio::stream`) at a time. Which file comes next
//! (the playlist, repeat, play counts) is decided in `main.rs`.
//!
//! It also *taps* the audio for the spectrum analyzer: each file's samples
//! pass through `Tap` on their way to the speakers, which keeps a copy of
//! the newest ones for the UI thread to read.

use std::{
    collections::VecDeque,
    fs::File,
    io::BufReader,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

#[cfg(not(target_os = "android"))]
use rodio::{DeviceSinkBuilder, MixerDeviceSink, mixer::Mixer};
use rodio::{ChannelCount, Decoder, Player, Sample, SampleRate, Source, source::SeekError};

use crate::spectrum::FFT_SIZE;

pub struct Audio {
    // Rust drops fields top to bottom, so the player goes before the
    // device it's connected to.
    player: Player,
    _device: Output,
    tapped: Arc<Tapped>,
}

#[cfg(not(target_os = "android"))]
type Output = MixerDeviceSink;
#[cfg(target_os = "android")]
type Output = android::Output;

/// Open the system's default sound output, returning it and the mixer
/// that feeds it.
#[cfg(not(target_os = "android"))]
fn open_output() -> Result<(Output, Mixer), String> {
    let mut device = DeviceSinkBuilder::from_default_device()
        .map_err(|e| e.to_string())?
        // rodio prints stream errors to stderr by default, which would
        // scribble over the TUI. Ignore them instead.
        .with_error_callback(|_| {})
        .open_sink_or_fallback()
        .map_err(|e| e.to_string())?;
    // Same for the "dropping DeviceSink" note printed on quit.
    device.log_on_drop(false);
    let mixer = device.mixer().clone();
    Ok((device, mixer))
}

#[cfg(target_os = "android")]
use android::open as open_output;

impl Audio {
    /// Open the system's default sound output.
    pub fn new() -> Result<Self, String> {
        let (device, mixer) = open_output()?;
        let player = Player::connect_new(&mixer);
        player.pause();
        Ok(Self {
            player,
            _device: device,
            tapped: Arc::default(),
        })
    }

    /// Replace whatever is loaded with `path`, paused at the start.
    /// Fails if the file can't be opened or its format can't be decoded.
    pub fn load(&self, path: &Path) -> Result<(), String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        let mut builder = Decoder::builder()
            .with_data(BufReader::new(file))
            // Knowing the size and that we can jump around in the file
            // makes seeking work (and fast).
            .with_byte_len(len)
            .with_seekable(true);
        // The extension tells the decoder what to expect, saving it
        // from guessing.
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            builder = builder.with_hint(ext);
        }
        let decoder = builder.build().map_err(|e| e.to_string())?;
        // Empty the queue (this also pauses and resets the position to 0),
        // then queue the new file, wrapped in the tap.
        self.player.clear();
        self.tapped.clear();
        self.player.append(Tap::new(decoder, self.tapped.clone()));
        Ok(())
    }

    /// Replace whatever is loaded with a live stream (radio), paused.
    pub fn load_live<S: Source + Send + 'static>(&self, source: S) {
        self.player.clear();
        self.tapped.clear();
        self.player.append(Tap::new(source, self.tapped.clone()));
    }

    pub fn play(&self) {
        self.player.play();
    }

    pub fn pause(&self) {
        self.player.pause();
    }

    /// Unload the file.
    pub fn stop(&self) {
        self.player.clear();
        self.tapped.clear();
    }

    /// Copy the newest mono samples into `out` (replacing what's there)
    /// and return their sample rate. Used by the spectrum analyzer.
    pub fn recent_samples(&self, out: &mut Vec<f32>) -> u32 {
        out.clear();
        out.extend(self.tapped.samples.lock().unwrap().iter());
        self.tapped.sample_rate.load(Ordering::Relaxed)
    }

    /// Jump to `secs` into the track.
    pub fn seek(&self, secs: f64) -> Result<(), String> {
        self.player
            .try_seek(Duration::from_secs_f64(secs.max(0.0)))
            .map_err(|e| e.to_string())
    }

    /// `percent` from 0 to 100. Squared, because hearing isn't linear:
    /// with a straight line, the bottom half of the slider would be
    /// almost all of the useful range.
    pub fn set_volume(&self, percent: u16) {
        let v = percent.min(100) as f32 / 100.0;
        self.player.set_volume(v * v);
    }

    /// Seconds into the loaded track.
    pub fn position(&self) -> f64 {
        self.player.get_pos().as_secs_f64()
    }

    /// True once the loaded track has played to the end (or nothing is
    /// loaded).
    pub fn finished(&self) -> bool {
        self.player.empty()
    }
}

// ─────────────────────────── the sample tap ───────────────────────────

/// Samples shared between the audio thread (writes) and the UI (reads).
#[derive(Default)]
struct Tapped {
    /// The newest `FFT_SIZE` samples, mixed down to mono. A `VecDeque` is
    /// a ring buffer: pushing at the back and dropping from the front are
    /// both cheap.
    samples: Mutex<VecDeque<f32>>,
    /// An atomic is a number two threads can share without a lock.
    sample_rate: AtomicU32,
}

impl Tapped {
    fn clear(&self) {
        self.samples.lock().unwrap().clear();
    }
}

/// Wraps a `Source` (here, the decoder) and passes every sample through
/// unchanged, keeping a mono copy in `Tapped`.
///
/// rodio's audio thread calls `next()` about 88,000 times a second (44.1 kHz
/// stereo) and must never wait, or you'd hear clicks. So samples are
/// collected in `pending` and handed over in batches, with `try_lock`: if
/// the UI happens to be reading at that moment, we keep them for the next
/// batch instead of blocking.
struct Tap<S> {
    inner: S,
    tapped: Arc<Tapped>,
    pending: Vec<f32>,
    /// Mixing channels into one: running sum and position within a frame
    /// (a frame is one sample per channel: left, right).
    frame_sum: f32,
    frame_pos: u16,
    channels: u16,
}

/// Samples per hand-over: ~6 ms at 44.1 kHz, small next to a 50 ms frame.
const BATCH: usize = 256;

impl<S: Source> Tap<S> {
    fn new(inner: S, tapped: Arc<Tapped>) -> Self {
        tapped
            .sample_rate
            .store(inner.sample_rate().get(), Ordering::Relaxed);
        Self {
            channels: inner.channels().get(),
            inner,
            tapped,
            pending: Vec::with_capacity(BATCH),
            frame_sum: 0.0,
            frame_pos: 0,
        }
    }

    fn hand_over(&mut self) {
        if let Ok(mut q) = self.tapped.samples.try_lock() {
            q.extend(self.pending.drain(..));
            let extra = q.len().saturating_sub(FFT_SIZE);
            q.drain(..extra);
        } else if self.pending.len() > FFT_SIZE {
            // The UI has held the lock for ages; these are stale anyway.
            self.pending.clear();
        }
    }
}

// A `Source` is an `Iterator` of samples plus some facts about them.
impl<S: Source> Iterator for Tap<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.frame_pos == 0 {
            // Re-read at every frame start, in case it changes mid-file.
            self.channels = self.inner.channels().get();
        }
        let s = self.inner.next()?;
        self.frame_sum += s;
        self.frame_pos += 1;
        if self.frame_pos >= self.channels {
            self.pending.push(self.frame_sum / self.channels as f32);
            self.frame_sum = 0.0;
            self.frame_pos = 0;
            if self.pending.len() >= BATCH {
                self.hand_over();
            }
        }
        Some(s)
    }
}

// Everything else is passed straight through to the decoder.
impl<S: Source> Source for Tap<S> {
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
        self.frame_sum = 0.0;
        self.frame_pos = 0;
        self.inner.try_seek(pos)
    }
}

// ───────────────────────────── Android ─────────────────────────────

/// Sound output on Android, straight through AAudio.
///
/// cpal (what rodio normally uses) can open AAudio, but it also calls into
/// Android's Java side, which only exists inside an app: in Termux there's
/// no Java VM, and it panics with "android context was not initialized".
/// So we open the stream with the `ndk` crate ourselves and let it pull
/// samples from a rodio mixer, which is all cpal was doing for us.
#[cfg(target_os = "android")]
mod android {
    use ndk::audio::{
        AudioCallbackResult, AudioDirection, AudioFormat, AudioPerformanceMode, AudioStream,
        AudioStreamBuilder,
    };
    use rodio::mixer::{self, Mixer};

    use super::{ChannelCount, SampleRate};

    pub struct Output {
        // Dropping the stream closes it.
        _stream: AudioStream,
    }

    pub fn open() -> Result<(Output, Mixer), String> {
        // Ask for 48 kHz stereo float. AAudio may hand us something else
        // (often the device's own rate); then open again with exactly what
        // it said, so our mixer matches the stream.
        let mut want = (48_000, 2, AudioFormat::PCM_Float);
        for _ in 0..3 {
            let (stream, mixer) = try_open(want)?;
            let got = (stream.sample_rate(), stream.channel_count(), stream.format());
            if got == want {
                stream.request_start().map_err(|e| e.to_string())?;
                return Ok((Output { _stream: stream }, mixer));
            }
            want = got;
        }
        Err(format!("AAudio wouldn't settle on a format (last: {want:?})"))
    }

    fn try_open(
        (rate, channels, format): (i32, i32, AudioFormat),
    ) -> Result<(AudioStream, Mixer), String> {
        let (Some(r), Some(c)) = (
            SampleRate::new(rate as u32),
            ChannelCount::new(channels as u16),
        ) else {
            return Err(format!("AAudio reported {rate} Hz, {channels} channels"));
        };
        if !matches!(format, AudioFormat::PCM_Float | AudioFormat::PCM_I16) {
            return Err(format!("unsupported AAudio format {format:?}"));
        }
        let (mixer, mut source) = mixer::mixer(c, r);
        let stream = AudioStreamBuilder::new()
            .map_err(|e| e.to_string())?
            .direction(AudioDirection::Output)
            .sample_rate(rate)
            .channel_count(channels)
            .format(format)
            // A music player doesn't need low latency; save battery.
            .performance_mode(AudioPerformanceMode::PowerSaving)
            // Called on AAudio's thread whenever it wants `frames` more
            // frames written to `data`.
            .data_callback(Box::new(move |_stream, data, frames| {
                let n = frames.max(0) as usize * channels as usize;
                // Silence when nothing is playing.
                let mut next = || source.next().unwrap_or(0.0);
                // SAFETY: AAudio gives us a buffer of `frames` frames of
                // `channels` samples each, in the format we opened with.
                unsafe {
                    if format == AudioFormat::PCM_Float {
                        let out = std::slice::from_raw_parts_mut(data as *mut f32, n);
                        out.iter_mut().for_each(|s| *s = next());
                    } else {
                        let out = std::slice::from_raw_parts_mut(data as *mut i16, n);
                        out.iter_mut()
                            .for_each(|s| *s = (next().clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
                    }
                }
                AudioCallbackResult::Continue
            }))
            .error_callback(Box::new(|_stream, _error| {}))
            .open_stream()
            .map_err(|e| e.to_string())?;
        Ok((stream, mixer))
    }
}
