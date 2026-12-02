//! Spectrum analysis: window → FFT → 21 log-spaced bands → the vendor's
//! auto-gain curve → 0..=6 levels.
//!
//! The curve is the one measured in the vendor daemon
//! (`features/music_rhythm.rs` at `0x1402adb30`, REPORT.md §2.3):
//!
//! ```text
//! avg   = sum(bands) / 21
//! floor = clamp(avg * 0.42, 0.012, 0.18)
//! head  = min(peak * 0.65, floor + 1.0)
//! x     = clamp((v - floor) / (head - floor), 0, 1)
//! y     = powf(x, 1.22)
//! level = roundf(y * 6)          // 0..=6
//! ```
//!
//! The vendor works on a 42-float vector and only ships the first 21; we keep
//! the same shape: 21 normalised values followed by the 21 raw band peaks
//! ([`Analysis::model_42`]). The 0.55 neighbour-smoothing pass that follows in
//! the binary is *not* applied — the measured frame takes the values straight
//! from the 21-value half, and applying it would change the byte output.

use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::error::Error;

/// Number of bands written to the frame.
pub const BAND_COUNT: usize = 21;
/// Default FFT size: 2048 samples, 42.7 ms at 48 kHz.
pub const DEFAULT_FFT_SIZE: usize = 2048;
/// Default hop: half a window (50 % overlap), 21.3 ms at 48 kHz → 46.9 fps.
pub const DEFAULT_HOP: usize = 1024;
/// Default capture rate.
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;
/// Lowest band edge.
pub const BAND_LOW_HZ: f32 = 40.0;
/// Highest band edge (above this the keyboard has nothing to show).
pub const BAND_HIGH_HZ: f32 = 16_000.0;

/// `floor = clamp(avg * 0.42, 0.012, 0.18)` (`0x1404fa170..0x1404fa178`).
pub const FLOOR_GAIN: f32 = 0.42;
/// Lower clamp of the noise floor.
pub const FLOOR_MIN: f32 = 0.012;
/// Upper clamp of the noise floor.
pub const FLOOR_MAX: f32 = 0.18;
/// `head = min(peak * 0.65, floor + 1.0)` (`0x1404fa17c`).
pub const HEAD_GAIN: f32 = 0.65;
/// Ceiling added to the floor before the `min`.
pub const HEAD_SPAN: f32 = 1.0;
/// Exponent of the perceptual curve (`0x1404fa180`).
pub const CURVE_EXPONENT: f32 = 1.22;

/// Window / FFT / band geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalysisParams {
    /// Capture sample rate in Hz.
    pub sample_rate: u32,
    /// FFT length in samples.
    pub fft_size: usize,
    /// Samples between two frames (50 % overlap when `hop = fft_size / 2`).
    pub hop: usize,
    /// First band edge, in Hz.
    pub band_low_hz: u32,
    /// Last band edge, in Hz.
    pub band_high_hz: u32,
}

impl Default for AnalysisParams {
    fn default() -> Self {
        Self {
            sample_rate: DEFAULT_SAMPLE_RATE,
            fft_size: DEFAULT_FFT_SIZE,
            hop: DEFAULT_HOP,
            band_low_hz: BAND_LOW_HZ as u32,
            band_high_hz: BAND_HIGH_HZ as u32,
        }
    }
}

impl AnalysisParams {
    /// Validate the geometry (power-of-two FFT, hop ≤ FFT, sane Nyquist).
    pub fn validate(&self) -> Result<(), Error> {
        if !self.fft_size.is_power_of_two() || self.fft_size < 64 {
            return Err(Error::config("fft_size must be a power of two ≥ 64"));
        }
        if self.hop == 0 || self.hop > self.fft_size {
            return Err(Error::config("hop must be in 1..=fft_size"));
        }
        if self.sample_rate < 8_000 {
            return Err(Error::config("sample_rate must be ≥ 8000 Hz"));
        }
        if self.band_low_hz < 20
            || self.band_high_hz as f32 >= self.sample_rate as f32 / 2.0
            || self.band_low_hz >= self.band_high_hz
        {
            return Err(Error::config("band edges must be 20 Hz..Nyquist"));
        }
        Ok(())
    }
}

/// One analysed block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Analysis {
    /// Raw band amplitudes, 0.0 = silence, 1.0 ≈ full-scale sine in that band.
    pub values: [f32; BAND_COUNT],
    /// Curve output before quantisation, already in 0.0..=1.0.
    pub normalised: [f32; BAND_COUNT],
    /// The 21 bytes that go to the keyboard.
    pub levels: [u8; BAND_COUNT],
    /// Noise floor used for this block.
    pub floor: f32,
    /// Headroom top used for this block.
    pub head: f32,
    /// Monotonic block counter, starting at 1 for the first emitted block.
    pub index: u64,
}

impl Analysis {
    /// The vendor's 42-float working vector: normalised values then raw peaks.
    pub fn model_42(&self) -> [f32; BAND_COUNT * 2] {
        let mut out = [0.0f32; BAND_COUNT * 2];
        out[..BAND_COUNT].copy_from_slice(&self.normalised);
        out[BAND_COUNT..].copy_from_slice(&self.values);
        out
    }

    /// Quantise to the frame level bytes (same as `self.levels`).
    pub fn frame_levels(&self) -> [u8; BAND_COUNT] {
        self.levels
    }
}

/// Apply the measured curve to 21 band amplitudes.
///
/// Split out so the quantiser can be tested without any audio. The vendor
/// divides by `head - floor`; at digital silence `head` is 0 and `floor` is
/// 0.012, which would turn a zero band into `x = 1` (full brightness). We
/// guard the degenerate span explicitly so silence stays dark, which is also
/// what the vendor shows in practice (its input vector is never exactly 0).
pub fn curve(values: &[f32; BAND_COUNT]) -> (f32, f32, [f32; BAND_COUNT]) {
    let mut normalised = [0.0f32; BAND_COUNT];
    let sum: f32 = values.iter().sum();
    let peak = values.iter().copied().fold(0.0f32, f32::max);
    let avg = sum / BAND_COUNT as f32;
    let floor = (avg * FLOOR_GAIN).clamp(FLOOR_MIN, FLOOR_MAX);
    let head = (peak * HEAD_GAIN).min(floor + HEAD_SPAN);
    let span = head - floor;
    if span > 0.0 {
        for (out, &v) in normalised.iter_mut().zip(values.iter()) {
            let x = ((v - floor) / span).clamp(0.0, 1.0);
            *out = x.powf(CURVE_EXPONENT);
        }
    }
    (floor, head, normalised)
}

/// Levels for 21 band amplitudes, 0..=6.
pub fn levels_from_values(values: &[f32; BAND_COUNT]) -> [u8; BAND_COUNT] {
    let (_, _, normalised) = curve(values);
    let mut levels = [0u8; BAND_COUNT];
    for (out, &v) in levels.iter_mut().zip(normalised.iter()) {
        *out = (v * 6.0).round().clamp(0.0, 6.0) as u8;
    }
    levels
}

/// Streaming analyser: feed mono samples, get one [`Analysis`] per hop.
pub struct Analyzer {
    params: AnalysisParams,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    window_sum: f32,
    band_ratio: f32,
    bins: [(usize, usize); BAND_COUNT],
    ring: Vec<f32>,
    pos: usize,
    filled: usize,
    since_hop: usize,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    blocks: u64,
}

impl Analyzer {
    /// Build an analyser. Returns [`Error::Config`] on impossible geometry.
    pub fn new(params: AnalysisParams) -> Result<Self, Error> {
        params.validate()?;
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(params.fft_size);
        let n = params.fft_size;

        // Periodic Hann window: coherent gain 0.5, so a full-scale sine in one
        // bin has |X| = N/4 and 2|X|/sum(w) = 1.0.
        let window: Vec<f32> = (0..n)
            .map(|i| {
                let t = 2.0 * std::f32::consts::PI * i as f32 / n as f32;
                0.5 - 0.5 * t.cos()
            })
            .collect();
        let window_sum: f32 = window.iter().sum();

        let bin_hz = params.sample_rate as f32 / n as f32;
        let ratio =
            (params.band_high_hz as f32 / params.band_low_hz as f32).powf(1.0 / BAND_COUNT as f32);
        let mut bins = [(0usize, 1usize); BAND_COUNT];
        for (i, slot) in bins.iter_mut().enumerate() {
            let lo = params.band_low_hz as f32 * ratio.powi(i as i32);
            let hi = params.band_low_hz as f32 * ratio.powi(i as i32 + 1);
            let start = ((lo / bin_hz).round() as usize).max(1).min(n / 2 - 1);
            let mut end = (hi / bin_hz).round() as usize;
            end = end.max(start + 1).min(n / 2);
            *slot = (start, end);
        }

        let scratch_len = fft.get_inplace_scratch_len();
        Ok(Self {
            params,
            fft,
            window,
            window_sum,
            band_ratio: ratio,
            bins,
            ring: vec![0.0; n],
            pos: 0,
            filled: 0,
            since_hop: 0,
            buffer: vec![Complex::new(0.0, 0.0); n],
            scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            blocks: 0,
        })
    }

    /// Geometry in use.
    pub fn params(&self) -> AnalysisParams {
        self.params
    }

    /// How many frames this analyser has emitted.
    pub fn blocks(&self) -> u64 {
        self.blocks
    }

    /// Seconds of audio that must arrive per emitted frame.
    pub fn hop_seconds(&self) -> f32 {
        self.params.hop as f32 / self.params.sample_rate as f32
    }

    /// Frequency range covered by each of the 21 bands, in Hz.
    ///
    /// The edges are log-spaced from `band_low_hz` to `band_high_hz`; a band
    /// value is the strongest bin inside its range.
    pub fn band_edges(&self) -> [(f32, f32); BAND_COUNT] {
        let mut out = [(0.0f32, 0.0f32); BAND_COUNT];
        let low = self.params.band_low_hz as f32;
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = (
                low * self.band_ratio.powi(i as i32),
                low * self.band_ratio.powi(i as i32 + 1),
            );
        }
        out
    }

    /// Index of the band whose range contains `hz` (clamped to the ends).
    pub fn band_for_hz(&self, hz: f32) -> usize {
        let edges = self.band_edges();
        if hz <= edges[0].0 {
            return 0;
        }
        for (i, &(lo, hi)) in edges.iter().enumerate() {
            if hz >= lo && hz < hi {
                return i;
            }
        }
        BAND_COUNT - 1
    }

    /// Push mono samples; the callback fires once per completed hop.
    pub fn push_mono(&mut self, samples: &[f32], mut on_block: impl FnMut(&Analysis)) {
        for &sample in samples {
            let sample = if sample.is_finite() { sample } else { 0.0 };
            self.ring[self.pos] = sample;
            self.pos = (self.pos + 1) % self.params.fft_size;
            if self.filled < self.params.fft_size {
                self.filled += 1;
            }
            self.since_hop += 1;
            if self.filled == self.params.fft_size && self.since_hop >= self.params.hop {
                self.since_hop = 0;
                let analysis = self.analyse();
                on_block(&analysis);
            }
        }
    }

    /// Convenience for tests and offline analysis: collect every frame.
    pub fn analyse_all(&mut self, samples: &[f32]) -> Vec<Analysis> {
        let mut out = Vec::new();
        self.push_mono(samples, |a| out.push(*a));
        out
    }

    /// Drop buffered audio and the frame counter.
    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.pos = 0;
        self.filled = 0;
        self.since_hop = 0;
        self.blocks = 0;
    }

    fn analyse(&mut self) -> Analysis {
        let n = self.params.fft_size;
        // De-interleave the ring buffer starting at the oldest sample.
        for i in 0..n {
            let s = self.ring[(self.pos + i) % n];
            self.buffer[i] = Complex::new(s * self.window[i], 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);

        let scale = 2.0 / self.window_sum;
        let mut values = [0.0f32; BAND_COUNT];
        for (band, &(start, end)) in self.bins.iter().enumerate() {
            let mut peak = 0.0f32;
            for bin in &self.buffer[start..end] {
                let mag = bin.norm() * scale;
                if mag > peak {
                    peak = mag;
                }
            }
            values[band] = peak;
        }

        self.blocks += 1;
        let (floor, head, normalised) = curve(&values);
        let mut levels = [0u8; BAND_COUNT];
        for (out, &v) in levels.iter_mut().zip(normalised.iter()) {
            *out = (v * 6.0).round().clamp(0.0, 6.0) as u8;
        }
        Analysis {
            values,
            normalised,
            levels,
            floor,
            head,
            index: self.blocks,
        }
    }
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new(AnalysisParams::default()).expect("default geometry is valid")
    }
}

/// Down-mix interleaved samples to mono by averaging channels.
pub fn downmix(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}
