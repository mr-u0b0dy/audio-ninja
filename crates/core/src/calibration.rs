// SPDX-License-Identifier: Apache-2.0

//! Room measurement and correction.
//!
//! A logarithmic sweep is played through one speaker and recorded at the
//! listening position. Dividing the recording's spectrum by the sweep's gives
//! the impulse response from that speaker to the microphone. From each
//! response: when the sound arrives, how loud it is, and where the room makes
//! peaks. [`solve_room`] turns the measurements into per-speaker delay, trim
//! and parametric EQ that only ever cut.

use crate::dsp::{BiquadCoefficients, BiquadFilter, FirFilter, PeqBand};
use rustfft::{num_complex::Complex, FftPlanner};
use serde::Serialize;
use std::f32::consts::PI;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct MeasurementConfig {
    pub sweep_duration: Duration,
    pub sample_rate: u32,
    pub sweep_type: SweepType,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SweepType {
    LogSweep { start_hz: u32, end_hz: u32 },
    Mls { length: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeasurementResult {
    pub impulse_response: Vec<f32>,
    pub sample_rate: u32,
    pub peak_index: Option<usize>,
    pub magnitude_response: Option<Vec<f32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CalibrationSolution {
    pub delays: Vec<Duration>,
    pub trims_db: Vec<f32>,
    pub peq: Vec<BiquadFilter>,
    pub fir: Option<FirFilter>,
}

pub trait Calibrator {
    fn measure(&mut self, cfg: &MeasurementConfig) -> anyhow::Result<MeasurementResult>;
    fn solve(&self, measurement: &MeasurementResult) -> anyhow::Result<CalibrationSolution>;
}

pub struct ReferenceCalibrator;

impl Calibrator for ReferenceCalibrator {
    fn measure(&mut self, cfg: &MeasurementConfig) -> anyhow::Result<MeasurementResult> {
        let frames = (cfg.sample_rate as f32 * cfg.sweep_duration.as_secs_f32()) as usize;
        Ok(MeasurementResult {
            impulse_response: vec![0.0; frames],
            sample_rate: cfg.sample_rate,
            peak_index: None,
            magnitude_response: None,
        })
    }

    fn solve(&self, _measurement: &MeasurementResult) -> anyhow::Result<CalibrationSolution> {
        Ok(CalibrationSolution {
            delays: vec![],
            trims_db: vec![],
            peq: vec![],
            fir: None,
        })
    }
}

/// Generate logarithmic sweep from start_hz to end_hz
pub fn generate_log_sweep(
    sample_rate: u32,
    duration: Duration,
    start_hz: u32,
    end_hz: u32,
) -> Vec<f32> {
    let frames = (sample_rate as f64 * duration.as_secs_f64()) as usize;
    let f1 = start_hz as f64;
    let f2 = end_hz as f64;
    let t_end = duration.as_secs_f64();
    // Exponential sweep: the instantaneous frequency goes from f1 to f2.
    // The phase reaches tens of thousands of radians, so it is kept in f64.
    let rate = (f2 / f1).ln();
    let k = t_end * f1 / rate;
    (0..frames)
        .map(|i| {
            let t = i as f64 / sample_rate as f64;
            let phase = 2.0 * std::f64::consts::PI * k * (rate * t / t_end).exp_m1();
            phase.sin() as f32
        })
        .collect()
}

/// Generate Maximum Length Sequence (MLS) of given length
pub fn generate_mls(length: u32) -> Vec<f32> {
    let n = length.next_power_of_two().trailing_zeros();
    let len = (1 << n) - 1;
    let mut sequence = Vec::with_capacity(len as usize);

    // Simple LFSR with taps for common lengths
    let taps = match n {
        7 => vec![7, 6],
        15 => vec![15, 14],
        17 => vec![17, 14],
        _ => vec![n, n - 1],
    };

    let mut state: u32 = 1;
    for _ in 0..len {
        let bit = state & 1;
        sequence.push(if bit == 1 { 1.0 } else { -1.0 });

        let mut feedback = 0;
        for &tap in &taps {
            feedback ^= (state >> (tap - 1)) & 1;
        }
        state = (state >> 1) | (feedback << (n - 1));
    }

    sequence
}

/// The first 100 ms of the impulse response in a recording of `reference_sweep`.
pub fn extract_ir_from_sweep(
    recorded: &[f32],
    reference_sweep: &[f32],
    sample_rate: u32,
) -> Vec<f32> {
    deconvolve(recorded, reference_sweep, (sample_rate / 10) as usize)
}

fn spectrum(x: &[f32], n: usize, planner: &mut FftPlanner<f64>) -> Vec<Complex<f64>> {
    let mut v = vec![Complex::new(0.0, 0.0); n];
    for (d, &s) in v.iter_mut().zip(x) {
        d.re = s as f64;
    }
    planner.plan_fft_forward(n).process(&mut v);
    v
}

fn inverse(mut v: Vec<Complex<f64>>, len: usize, planner: &mut FftPlanner<f64>) -> Vec<f32> {
    let n = v.len();
    planner.plan_fft_inverse(n).process(&mut v);
    let mut out: Vec<f32> = v
        .iter()
        .take(len)
        .map(|c| (c.re / n as f64) as f32)
        .collect();
    out.resize(len, 0.0);
    out
}

/// Linear convolution of `a` and `b`, computed with an FFT.
pub fn convolve(a: &[f32], b: &[f32]) -> Vec<f32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let len = a.len() + b.len() - 1;
    let n = len.next_power_of_two();
    let mut planner = FftPlanner::new();
    let mut fa = spectrum(a, n, &mut planner);
    let fb = spectrum(b, n, &mut planner);
    for (x, y) in fa.iter_mut().zip(&fb) {
        *x *= y;
    }
    inverse(fa, len, &mut planner)
}

/// The impulse response (first `ir_len` samples) that turned `sweep` into
/// `recorded`: the recording's spectrum divided by the sweep's.
///
/// The division is regularised: where the sweep has energy the result is
/// exact, and outside its band (below its start, above its end) the
/// response is pushed to zero instead of amplifying noise.
pub fn deconvolve(recorded: &[f32], sweep: &[f32], ir_len: usize) -> Vec<f32> {
    if recorded.is_empty() || sweep.is_empty() {
        return vec![0.0; ir_len];
    }
    let n = (recorded.len() + sweep.len()).next_power_of_two();
    let mut planner = FftPlanner::new();
    let mut fr = spectrum(recorded, n, &mut planner);
    for (r, w) in fr.iter_mut().zip(&inverse_sweep(sweep, n, &mut planner)) {
        *r *= w;
    }
    inverse(fr, ir_len, &mut planner)
}

/// What [`deconvolve`] multiplies a recording's spectrum of `n` bins by.
fn inverse_sweep(sweep: &[f32], n: usize, planner: &mut FftPlanner<f64>) -> Vec<Complex<f64>> {
    let mut fs = spectrum(sweep, n, planner);
    let max_power = fs.iter().map(|c| c.norm_sqr()).fold(0.0, f64::max);
    for s in &mut fs {
        let power = s.norm_sqr();
        let eps = if power > max_power * 1e-4 {
            max_power * 1e-9
        } else {
            max_power * 1e-2
        };
        *s = s.conj() / (power + eps);
    }
    fs
}

/// Where the impulse response peaks, in samples, between samples
/// (parabolic interpolation of the largest magnitude).
pub fn peak_position(ir: &[f32]) -> Option<f64> {
    let (i, &v) = ir
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
    (v != 0.0).then(|| between_samples(ir, i))
}

/// The top of the peak of `ir` whose largest sample is `i`.
fn between_samples(ir: &[f32], i: usize) -> f64 {
    if i == 0 || i + 1 >= ir.len() {
        return i as f64;
    }
    let (a, b, c) = (
        ir[i - 1].abs() as f64,
        ir[i].abs() as f64,
        ir[i + 1].abs() as f64,
    );
    let den = a - 2.0 * b + c;
    if den.abs() < 1e-12 {
        return i as f64;
    }
    i as f64 + (0.5 * (a - c) / den).clamp(-0.5, 0.5)
}

/// How far below its loudest echo the sound straight from a speaker may be.
/// The ripples before a peak, which the end of the sweep's band makes, are
/// smaller.
const DIRECT_SHARE: f32 = 0.4;
/// An echo that is louder than the straight sound comes within this time.
const LOUDEST_ECHO_MS: f64 = 15.0;

/// The first peak of `ir` that is nearly as large as its largest, at `peak`.
fn first_arrival(ir: &[f32], peak: f64, sample_rate: u32) -> f64 {
    let top = (peak.round() as usize).min(ir.len() - 1);
    let least = ir[top].abs() * DIRECT_SHARE;
    let from = top.saturating_sub(ms(LOUDEST_ECHO_MS, sample_rate)).max(1);
    (from..top)
        .find(|&i| {
            let x = ir[i].abs();
            x >= least && x >= ir[i - 1].abs() && x >= ir[i + 1].abs()
        })
        .map_or(peak, |i| between_samples(ir, i))
}

/// A magnitude response on a logarithmic frequency grid.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Response {
    pub freqs: Vec<f64>,
    pub db: Vec<f64>,
}

impl Response {
    /// Power mean over `lo..=hi` Hz, in dB.
    pub fn band_level(&self, (lo, hi): (f64, f64)) -> f64 {
        let (sum, n) = self
            .freqs
            .iter()
            .zip(&self.db)
            .filter(|(f, _)| (lo..=hi).contains(*f))
            .fold((0.0, 0), |(s, n), (_, db)| {
                (s + 10f64.powf(db / 10.0), n + 1)
            });
        if n == 0 {
            return f64::NEG_INFINITY;
        }
        10.0 * (sum / n as f64).log10()
    }
}

/// The magnitude response of `ir`, smoothed over 1/`fraction` octave, at
/// `points_per_octave` points from 20 Hz to 20 kHz (or near Nyquist).
pub fn smoothed_response(
    ir: &[f32],
    sample_rate: u32,
    fraction: f64,
    points_per_octave: usize,
) -> Response {
    let n = (ir.len() * 2).next_power_of_two().max(8192);
    let mut planner = FftPlanner::new();
    let power: Vec<f64> = spectrum(ir, n, &mut planner)[..n / 2 + 1]
        .iter()
        .map(|c| c.norm_sqr())
        .collect();
    smooth(&power, sample_rate, fraction, points_per_octave)
}

/// [`smoothed_response`] of a power spectrum from 0 Hz to Nyquist.
fn smooth(power: &[f64], sample_rate: u32, fraction: f64, points_per_octave: usize) -> Response {
    let bin_hz = sample_rate as f64 / 2.0 / (power.len() - 1) as f64;
    let top = 20_000f64.min(0.45 * sample_rate as f64);
    let step = 2f64.powf(1.0 / points_per_octave as f64);
    let half = 2f64.powf(1.0 / (2.0 * fraction));

    let (mut freqs, mut db) = (Vec::new(), Vec::new());
    let mut f = 20.0;
    while f <= top {
        let lo = ((f / half / bin_hz).floor() as usize).min(power.len() - 1);
        let hi = ((f * half / bin_hz).ceil() as usize).clamp(lo, power.len() - 1);
        let mean = power[lo..=hi].iter().sum::<f64>() / (hi - lo + 1) as f64;
        freqs.push(f);
        db.push(10.0 * (mean + 1e-30).log10());
        f *= step;
    }
    Response { freqs, db }
}

/// What one speaker's impulse response says.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImpulseAnalysis {
    /// When the sound arrives, from the start of the recording.
    pub arrival_s: f64,
    /// When its first sound arrives, straight from the speaker. An echo that
    /// is louder than that makes `arrival_s` later.
    pub direct_s: f64,
    /// Level in the speaker's level band, in dB.
    pub level_db: f64,
    /// 1/6-octave smoothed response of the first 300 ms after arrival.
    pub response: Response,
}

/// Level bands: mid-range for full-range speakers, the LFE's own band for subs.
pub const MAIN_LEVEL_BAND_HZ: (f64, f64) = (500.0, 2000.0);
pub const LFE_LEVEL_BAND_HZ: (f64, f64) = (40.0, 100.0);

/// Arrival, level in `level_band_hz` and smoothed response of `ir`.
pub fn analyze_ir(
    ir: &[f32],
    sample_rate: u32,
    level_band_hz: (f64, f64),
) -> Option<ImpulseAnalysis> {
    let peak = peak_position(ir)?;
    let response = windowed_response(ir, peak as usize, sample_rate);
    Some(ImpulseAnalysis {
        arrival_s: peak / sample_rate as f64,
        direct_s: first_arrival(ir, peak, sample_rate) / sample_rate as f64,
        level_db: response.band_level(level_band_hz),
        response,
    })
}

/// 1/6-octave smoothed response of the 300 ms of `ir` from just before `peak`.
fn windowed_response(ir: &[f32], peak: usize, sample_rate: u32) -> Response {
    let start = peak.saturating_sub(ms(2.0, sample_rate));
    let len = (ir.len() - start).min(ms(WINDOW_MS, sample_rate));
    let mut window = ir[start..start + len].to_vec();
    for (x, w) in window.iter_mut().zip(fade_out(len)) {
        *x *= w as f32;
    }
    smoothed_response(&window, sample_rate, SMOOTHING, POINTS_PER_OCTAVE)
}

const WINDOW_MS: f64 = 300.0;
const SMOOTHING: f64 = 6.0;
const POINTS_PER_OCTAVE: usize = 24;

fn ms(ms: f64, sample_rate: u32) -> usize {
    (sample_rate as f64 * ms / 1000.0) as usize
}

/// A window of `len` whose last quarter fades out, so the cut does not ring.
fn fade_out(len: usize) -> impl Iterator<Item = f64> {
    let fade = len / 4;
    (0..len).map(move |i| {
        let into = (i + fade).saturating_sub(len);
        if into == 0 {
            1.0
        } else {
            0.5 * (1.0 + (std::f64::consts::PI * into as f64 / fade as f64).cos())
        }
    })
}

/// How [`auto_peq`] places bands.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoEqOptions {
    pub max_bands: usize,
    pub min_hz: f64,
    pub max_hz: f64,
    /// Peaks smaller than this above the target are left alone.
    pub threshold_db: f64,
    pub max_cut_db: f64,
}

impl Default for AutoEqOptions {
    fn default() -> Self {
        Self {
            max_bands: 5,
            min_hz: 20.0,
            max_hz: 500.0,
            threshold_db: 3.0,
            max_cut_db: 12.0,
        }
    }
}

/// Cut the largest peaks of `response` above `target_db`, one band at a
/// time. Dips are left alone: boosting a room null wastes power and does
/// not fill it.
pub fn auto_peq(
    response: &Response,
    target_db: f64,
    sample_rate: u32,
    opts: &AutoEqOptions,
) -> Vec<PeqBand> {
    let mut cur = response.db.clone();
    let freqs = &response.freqs;
    let range: Vec<usize> = (0..freqs.len())
        .filter(|&i| (opts.min_hz..=opts.max_hz).contains(&freqs[i]))
        .collect();
    let mut bands = Vec::new();
    while bands.len() < opts.max_bands {
        let Some(&i) = range.iter().max_by(|&&a, &&b| cur[a].total_cmp(&cur[b])) else {
            break;
        };
        let excess = cur[i] - target_db;
        if excess < opts.threshold_db {
            break;
        }
        // Width between the points where half the excess (in dB) remains.
        let half = target_db + excess / 2.0;
        let (mut lo, mut hi) = (i, i);
        while lo > 0 && cur[lo - 1] > half {
            lo -= 1;
        }
        while hi + 1 < cur.len() && cur[hi + 1] > half {
            hi += 1;
        }
        let octaves = (freqs[hi] / freqs[lo]).log2().max(1.0 / 12.0);
        let span = 2f64.powf(octaves);
        let q = (span.sqrt() / (span - 1.0)).clamp(0.7, 10.0);
        let band = PeqBand {
            freq_hz: freqs[i] as f32,
            gain_db: -excess.min(opts.max_cut_db) as f32,
            q: q as f32,
        };
        for (c, &f) in cur.iter_mut().zip(freqs) {
            *c += band.response_db(f, sample_rate);
        }
        bands.push(band);
    }
    bands
}

/// One speaker's measurement, ready for [`solve_room`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeakerMeasurement {
    pub speaker_id: String,
    pub is_lfe: bool,
    pub analysis: ImpulseAnalysis,
}

/// Deconvolve and analyse one speaker's recording of `sweep`.
pub fn measure_speaker(
    speaker_id: &str,
    is_lfe: bool,
    recorded: &[f32],
    sweep: &[f32],
    sample_rate: u32,
) -> Option<SpeakerMeasurement> {
    let ir_len = recorded
        .len()
        .saturating_sub(sweep.len())
        .max(sample_rate as usize / 2);
    let ir = deconvolve(recorded, sweep, ir_len);
    let band = if is_lfe {
        LFE_LEVEL_BAND_HZ
    } else {
        MAIN_LEVEL_BAND_HZ
    };
    Some(SpeakerMeasurement {
        speaker_id: speaker_id.to_string(),
        is_lfe,
        analysis: analyze_ir(&ir, sample_rate, band)?,
    })
}

/// Corrections for one speaker.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeakerCorrection {
    pub speaker_id: String,
    /// Measured arrival and level, for display.
    pub arrival_ms: f64,
    pub level_db: f64,
    /// Delay that lines this speaker up with the farthest one.
    pub delay_ms: f32,
    /// Cut that brings this speaker down to the quietest one.
    pub trim_db: f32,
    pub peq: Vec<PeqBand>,
}

/// Delay, trim and EQ for every measured speaker: arrivals are lined up
/// with the latest one, levels brought down to the quietest one, and room
/// peaks cut. Only differences between speakers are used, so the latency of
/// the playback and recording chain cancels out.
pub fn solve_room(measurements: &[SpeakerMeasurement], sample_rate: u32) -> Vec<SpeakerCorrection> {
    let latest = measurements
        .iter()
        .map(|m| m.analysis.arrival_s)
        .fold(f64::NEG_INFINITY, f64::max);
    let quietest = measurements
        .iter()
        .map(|m| m.analysis.level_db)
        .fold(f64::INFINITY, f64::min);
    measurements
        .iter()
        .map(|m| {
            let a = &m.analysis;
            let opts = if m.is_lfe {
                AutoEqOptions {
                    max_hz: 150.0,
                    ..AutoEqOptions::default()
                }
            } else {
                AutoEqOptions::default()
            };
            // Rounded to what can be heard (and read).
            let round = |x: f64, step: f64| ((x / step).round() * step) as f32;
            let delay_ms =
                ((latest - a.arrival_s) * 1000.0).clamp(0.0, crate::router::MAX_DELAY_MS as f64);
            SpeakerCorrection {
                speaker_id: m.speaker_id.clone(),
                arrival_ms: a.arrival_s * 1000.0,
                level_db: a.level_db,
                delay_ms: round(delay_ms, 0.01),
                trim_db: round((quietest - a.level_db).clamp(-60.0, 0.0), 0.1),
                peq: auto_peq(&a.response, a.level_db, sample_rate, &opts)
                    .into_iter()
                    .map(|b| PeqBand {
                        freq_hz: round(b.freq_hz as f64, 0.1),
                        gain_db: round(b.gain_db as f64, 0.1),
                        q: round(b.q as f64, 0.01),
                    })
                    .collect(),
            }
        })
        .collect()
}

/// Find peak in impulse response (for delay detection)
pub fn find_ir_peak(ir: &[f32]) -> Option<usize> {
    ir.iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.abs().partial_cmp(&b.abs()).unwrap())
        .map(|(idx, _)| idx)
}

/// Compute delay from IR peak
pub fn compute_delay(peak_index: usize, sample_rate: u32) -> Duration {
    Duration::from_secs_f32(peak_index as f32 / sample_rate as f32)
}

/// Compute RMS level for trim calculation
pub fn compute_rms(signal: &[f32]) -> f32 {
    let sum_sq: f32 = signal.iter().map(|x| x * x).sum();
    (sum_sq / signal.len() as f32).sqrt()
}

/// Convert RMS to dB SPL (assuming reference level)
pub fn rms_to_db(rms: f32) -> f32 {
    20.0 * rms.log10()
}

/// Design parametric EQ biquad filter
pub fn design_peq(center_hz: f32, gain_db: f32, q: f32, sample_rate: u32) -> BiquadFilter {
    let a = 10_f32.powf(gain_db / 40.0);
    let omega = 2.0 * PI * center_hz / sample_rate as f32;
    let alpha = omega.sin() / (2.0 * q);

    let b0 = 1.0 + alpha * a;
    let b1 = -2.0 * omega.cos();
    let b2 = 1.0 - alpha * a;
    let a0 = 1.0 + alpha / a;
    let a1 = -2.0 * omega.cos();
    let a2 = 1.0 - alpha / a;

    BiquadFilter {
        coeffs: BiquadCoefficients {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        },
        gain_db,
    }
}

/// Design low-shelf filter
pub fn design_low_shelf(corner_hz: f32, gain_db: f32, sample_rate: u32) -> BiquadFilter {
    let a = 10_f32.powf(gain_db / 40.0);
    let omega = 2.0 * PI * corner_hz / sample_rate as f32;
    let alpha = omega.sin() / 2.0;

    let b0 = a * ((a + 1.0) - (a - 1.0) * omega.cos() + 2.0 * a.sqrt() * alpha);
    let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * omega.cos());
    let b2 = a * ((a + 1.0) - (a - 1.0) * omega.cos() - 2.0 * a.sqrt() * alpha);
    let a0 = (a + 1.0) + (a - 1.0) * omega.cos() + 2.0 * a.sqrt() * alpha;
    let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * omega.cos());
    let a2 = (a + 1.0) + (a - 1.0) * omega.cos() - 2.0 * a.sqrt() * alpha;

    BiquadFilter {
        coeffs: BiquadCoefficients {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        },
        gain_db,
    }
}

/// Design high-shelf filter
pub fn design_high_shelf(corner_hz: f32, gain_db: f32, sample_rate: u32) -> BiquadFilter {
    let a = 10_f32.powf(gain_db / 40.0);
    let omega = 2.0 * PI * corner_hz / sample_rate as f32;
    let alpha = omega.sin() / 2.0;

    let b0 = a * ((a + 1.0) + (a - 1.0) * omega.cos() + 2.0 * a.sqrt() * alpha);
    let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * omega.cos());
    let b2 = a * ((a + 1.0) + (a - 1.0) * omega.cos() - 2.0 * a.sqrt() * alpha);
    let a0 = (a + 1.0) - (a - 1.0) * omega.cos() + 2.0 * a.sqrt() * alpha;
    let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * omega.cos());
    let a2 = (a + 1.0) - (a - 1.0) * omega.cos() - 2.0 * a.sqrt() * alpha;

    BiquadFilter {
        coeffs: BiquadCoefficients {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        },
        gain_db,
    }
}

/// Sweeps for several speakers in one output stream: each speaker in turn,
/// then the first one again.
///
/// One continuous recording of the whole sequence is analysed. Every sweep
/// starts at a known frame of the output, so the speakers' arrival times
/// can be compared even though nobody knows when the recording started.
/// The first speaker is played once more at the end: if the recorder's clock
/// runs at a slightly different rate from the output's, its arrivals differ
/// and the difference is removed from every speaker.
///
/// [`repeated`](Self::repeated) adds what a noisy room needs: quiet before
/// each speaker, to hear the room alone, and several sweeps of each.
#[derive(Clone, Debug)]
pub struct SweepSequence {
    pub sample_rate: u32,
    /// The sweep at full scale, with short fades so it starts and stops
    /// without a click.
    pub sweep: Vec<f32>,
    /// Speaker id and whether it is the LFE, in measuring order.
    pub speakers: Vec<(String, bool)>,
    /// Sweeps of each speaker.
    pub repeats: usize,
    /// Quiet before each speaker's first sweep.
    pub noise_frames: u64,
    /// Start frame of each step: every speaker's sweeps, then the first
    /// speaker again.
    pub starts: Vec<u64>,
    pub total_frames: u64,
    /// From the start of a sweep to the end of its decay.
    spacing: u64,
}

/// What a [`SweepSequence`] is doing at some frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Nothing plays: the room is heard alone, before `speaker` plays.
    Noise { speaker: usize },
    /// Sweep `repeat` (from 0) of `speaker`, or its decay.
    Sweep { speaker: usize, repeat: usize },
    /// The first speaker once more.
    Check,
}

/// Silence kept before the window in which a speaker's arrival is looked for.
const WINDOW_MARGIN_S: f64 = 0.05;
const FADE_S: f64 = 0.005;

impl SweepSequence {
    /// One sweep per speaker. `tail_seconds` of silence follow each sweep,
    /// for the room to decay.
    pub fn new(
        speakers: Vec<(String, bool)>,
        sweep_seconds: f64,
        tail_seconds: f64,
        sample_rate: u32,
    ) -> Self {
        let top = 20_000u32.min((0.45 * sample_rate as f64) as u32);
        let mut sweep =
            generate_log_sweep(sample_rate, Duration::from_secs_f64(sweep_seconds), 20, top);
        let fade = ((FADE_S * sample_rate as f64) as usize).min(sweep.len() / 2);
        let n = sweep.len();
        for i in 0..fade {
            let w = (0.5 - 0.5 * (std::f64::consts::PI * i as f64 / fade as f64).cos()) as f32;
            sweep[i] *= w;
            sweep[n - 1 - i] *= w;
        }
        let spacing = n as u64 + (tail_seconds * sample_rate as f64) as u64;
        Self {
            sample_rate,
            sweep,
            speakers,
            repeats: 1,
            noise_frames: 0,
            starts: Vec::new(),
            total_frames: 0,
            spacing,
        }
        .repeated(1, 0.0)
    }

    /// `repeats` sweeps of each speaker, after `noise_seconds` of quiet.
    pub fn repeated(mut self, repeats: usize, noise_seconds: f64) -> Self {
        self.repeats = repeats.max(1);
        self.noise_frames = (noise_seconds * self.sample_rate as f64) as u64;
        self.starts.clear();
        let mut at = 0;
        for _ in &self.speakers {
            at += self.noise_frames;
            for _ in 0..self.repeats {
                self.starts.push(at);
                at += self.spacing;
            }
        }
        if !self.speakers.is_empty() {
            self.starts.push(at);
            at += self.spacing;
        }
        self.total_frames = at;
        self
    }

    /// Index into `speakers` of the speaker playing step `step`.
    pub fn step_speaker(&self, step: usize) -> usize {
        let speaker = step / self.repeats;
        if speaker < self.speakers.len() {
            speaker
        } else {
            0
        }
    }

    /// The step being played at `frame`, if any.
    pub fn step_at(&self, frame: u64) -> Option<usize> {
        if frame >= self.total_frames {
            return None;
        }
        self.starts.iter().rposition(|&s| s <= frame)
    }

    /// What happens at `frame`; `None` once everything has played.
    pub fn stage_at(&self, frame: u64) -> Option<Stage> {
        if frame >= self.total_frames {
            return None;
        }
        let Some(step) = self.step_at(frame) else {
            return Some(Stage::Noise { speaker: 0 });
        };
        let (speaker, repeat) = (step / self.repeats, step % self.repeats);
        Some(if speaker >= self.speakers.len() {
            Stage::Check
        } else if frame >= self.starts[step] + self.spacing {
            Stage::Noise {
                speaker: speaker + 1,
            }
        } else {
            Stage::Sweep { speaker, repeat }
        })
    }

    /// The sweep at `level_db` below full scale.
    pub fn signal(&self, level_db: f64) -> Vec<f32> {
        let gain = 10f64.powf(level_db / 20.0) as f32;
        self.sweep.iter().map(|x| x * gain).collect()
    }

    /// The steps that are sweeps of `speaker`, without the check at the end.
    fn steps_of(&self, speaker: usize) -> std::ops::Range<usize> {
        speaker * self.repeats..(speaker + 1) * self.repeats
    }
}

/// How far a speaker stands above the noise in one band.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct BandSnr {
    pub from_hz: f64,
    pub to_hz: f64,
    /// The speaker's own level over the most that noise adds to its measured
    /// response anywhere in the band, after averaging.
    pub snr_db: f64,
}

const BAND_EDGES_HZ: [f64; 8] = [20.0, 50.0, 100.0, 200.0, 500.0, 2000.0, 8000.0, 20_000.0];

/// What a speaker needs in every band its corrections come from. Noise this
/// far down moves the response by 1.5 dB at most.
pub const MIN_SNR_DB: f64 = 15.0;
/// A sweep is dropped when it agrees this much worse than the best two...
const OUTLIER_DB: f64 = 10.0;
/// ...unless it agrees this well, which is more than enough.
const GOOD_AGREEMENT_DB: f64 = 30.0;

/// The highest frequency the corrections of a speaker use.
fn used_up_to(is_lfe: bool) -> f64 {
    if is_lfe {
        200.0
    } else {
        2000.0
    }
}

/// What a speaker's level is measured in.
pub(crate) fn level_band(is_lfe: bool) -> (f64, f64) {
    if is_lfe {
        LFE_LEVEL_BAND_HZ
    } else {
        MAIN_LEVEL_BAND_HZ
    }
}

/// `level_db` over the largest value of `noise` in each band.
fn band_snr(level_db: f64, noise: &Response) -> Vec<BandSnr> {
    BAND_EDGES_HZ
        .windows(2)
        .filter_map(|w| {
            let peak = noise
                .freqs
                .iter()
                .zip(&noise.db)
                .filter(|(f, _)| (w[0]..w[1]).contains(*f))
                .map(|(_, db)| *db)
                .fold(f64::NEG_INFINITY, f64::max);
            peak.is_finite().then(|| BandSnr {
                from_hz: w[0],
                to_hz: w[1],
                snr_db: level_db - peak,
            })
        })
        .collect()
}

/// The worst band among those the corrections use.
fn worst_snr(bands: &[BandSnr], is_lfe: bool) -> f64 {
    bands
        .iter()
        .filter(|b| b.to_hz <= used_up_to(is_lfe))
        .map(|b| b.snr_db)
        .fold(f64::INFINITY, f64::min)
}

/// Why speakers could not be measured, in words for the listener.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MeasureError {
    /// Steady noise in part of the spectrum.
    #[error("too noisy {}. Is a fan or dishwasher running?", range_text(*.from_hz, *.to_hz))]
    TooNoisy {
        speaker_id: String,
        /// `None` from the lowest frequency.
        from_hz: Option<f64>,
        to_hz: f64,
    },
    /// Noise where the speaker should be loudest.
    #[error(
        "speaker {speaker_id} is barely above the noise. Is it on and connected, or is \
         something loud running?"
    )]
    BarelyHeard { speaker_id: String },
    /// Its sweeps differ, though the room was quiet before them.
    #[error(
        "noises came and went while speaker {speaker_id} played. Keep the room quiet and \
         measure again"
    )]
    Unsteady { speaker_id: String },
    #[error("{0}")]
    Failed(String),
}

fn range_text(from_hz: Option<f64>, to_hz: f64) -> String {
    match from_hz {
        Some(from) => format!("between {from:.0} and {to_hz:.0} Hz"),
        None => format!("below {to_hz:.0} Hz"),
    }
}

impl MeasureError {
    /// A louder sweep stands out better from this kind of noise.
    pub fn louder_helps(&self) -> bool {
        matches!(self, Self::TooNoisy { .. } | Self::BarelyHeard { .. })
    }
}

/// Steady noise that leaves too little of `speaker_id`'s measurement.
fn check_steady_noise(
    speaker_id: &str,
    is_lfe: bool,
    bands: &[BandSnr],
) -> Result<(), MeasureError> {
    let used: Vec<&BandSnr> = bands
        .iter()
        .filter(|b| b.to_hz <= used_up_to(is_lfe))
        .collect();
    let noisy = |b: &&&BandSnr| b.snr_db < MIN_SNR_DB;
    let Some(first) = used.iter().position(|b| noisy(&b)) else {
        return Ok(());
    };
    let speaker_id = speaker_id.to_string();
    let (from, to) = level_band(is_lfe);
    let middle = (from * to).sqrt();
    if used
        .iter()
        .filter(noisy)
        .any(|b| (b.from_hz..b.to_hz).contains(&middle))
    {
        return Err(MeasureError::BarelyHeard { speaker_id });
    }
    let run = used[first..].iter().take_while(noisy).count();
    Err(MeasureError::TooNoisy {
        speaker_id,
        from_hz: (first > 0).then(|| used[first].from_hz),
        to_hz: used[first + run - 1].to_hz,
    })
}

/// What a recording of a [`SweepSequence`] says about each speaker.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SequenceAnalysis {
    /// One per speaker, in the sequence's order. Arrivals are relative to a
    /// common, unknown origin: only their differences mean anything.
    pub measurements: Vec<SpeakerMeasurement>,
    /// How much faster (+) the recorder's clock ran than the output's.
    pub drift_ppm: f64,
    /// Peak of each speaker's impulse response over the noise before it.
    pub snr_db: Vec<Option<f64>>,
    /// Each speaker's signal-to-noise ratio by band. Empty for a sequence
    /// with neither quiet nor repeats, which say what is noise.
    pub bands: Vec<Vec<BandSnr>>,
    /// Sweeps of each speaker that were averaged; the others were spoiled.
    pub sweeps_used: Vec<usize>,
    pub warnings: Vec<String>,
}

/// Find every speaker of `seq` in `recording` (mono, at `seq.sample_rate`).
pub fn analyze_sequence(
    recording: &[f32],
    seq: &SweepSequence,
) -> Result<SequenceAnalysis, String> {
    SequenceAnalyzer::new(seq.clone())
        .finish(recording)
        .map_err(|e| e.to_string())
}

/// Impulse responses of one speaker's sweeps, on a common time axis: sample
/// 0 of each is `from` frames after the start of its sweep, in the recording.
struct Heard {
    from: usize,
    /// The sweep whose time the averaged response keeps.
    reference: usize,
    average: Vec<f32>,
    analysis: ImpulseAnalysis,
    snr_db: Option<f64>,
    bands: Vec<BandSnr>,
    used: usize,
    /// Frames between two sweeps, and how much later than that the second
    /// one arrived.
    lags: Vec<(f64, f64)>,
}

/// Analyses a [`SweepSequence`] while it is being recorded, speaker by
/// speaker, so that a run that can't succeed needn't play to the end.
pub struct SequenceAnalyzer {
    seq: SweepSequence,
    /// When the first sweep arrived, from the start of the recording.
    latency: Option<usize>,
    heard: Vec<Heard>,
}

impl SequenceAnalyzer {
    pub fn new(seq: SweepSequence) -> Self {
        Self {
            seq,
            latency: None,
            heard: Vec::new(),
        }
    }

    /// Speakers analysed so far.
    pub fn speakers_done(&self) -> usize {
        self.heard.len()
    }

    /// Analyse the speakers that `recording`, everything recorded so far,
    /// has all of. Fails for the first that is lost in the noise.
    pub fn advance(&mut self, recording: &[f32]) -> Result<(), MeasureError> {
        while self.heard.len() < self.seq.speakers.len() {
            let last = self.seq.steps_of(self.heard.len()).end - 1;
            let end = (self.seq.starts[last] + self.seq.spacing) as usize;
            if recording.len() < end || recording.len() < end + self.latency(recording)? {
                break;
            }
            self.hear_next(recording)?;
        }
        Ok(())
    }

    /// The result, from the whole recording.
    pub fn finish(mut self, recording: &[f32]) -> Result<SequenceAnalysis, MeasureError> {
        let rate = self.seq.sample_rate as f64;
        if self.seq.speakers.is_empty() {
            return Err(MeasureError::Failed("no speakers to measure".into()));
        }
        if recording.len() < self.seq.total_frames as usize {
            return Err(MeasureError::Failed(format!(
                "the recording is {:.1} s, shorter than the {:.1} s of sweeps",
                recording.len() as f64 / rate,
                self.seq.total_frames as f64 / rate
            )));
        }
        while self.heard.len() < self.seq.speakers.len() {
            self.hear_next(recording)?;
        }
        self.solve(recording)
    }

    fn secs(&self, s: f64) -> usize {
        (s * self.seq.sample_rate as f64) as usize
    }

    /// Found in the first speaker's clearest sweep.
    fn latency(&mut self, recording: &[f32]) -> Result<usize, MeasureError> {
        if let Some(latency) = self.latency {
            return Ok(latency);
        }
        let spacing = self.seq.spacing as usize;
        let len = spacing + self.secs(1.0);
        let latency = self
            .seq
            .steps_of(0)
            .filter_map(|step| {
                let start = self.seq.starts[step] as usize;
                let part = &recording[start..recording.len().min(start + len)];
                let ir = deconvolve(part, &self.seq.sweep, part.len());
                clearest_peak(&ir[..spacing.min(ir.len())])
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or_else(|| {
                MeasureError::Failed("nothing was recorded: check the microphone".into())
            })?
            .0;
        self.latency = Some(latency);
        Ok(latency)
    }

    /// The impulse response of step `step`, whose sweep arrives
    /// `WINDOW_MARGIN_S` in if its speaker is as far away as the first.
    fn step_response(&self, recording: &[f32], step: usize, base: usize) -> Vec<f32> {
        let from = (self.seq.starts[step] as usize + base).min(recording.len());
        let to = (from + self.seq.spacing as usize).min(recording.len());
        deconvolve(&recording[from..to], &self.seq.sweep, to - from)
    }

    /// From a sweep's start to the window its arrival is looked for in.
    fn base(&self, latency: usize) -> usize {
        latency.saturating_sub(self.secs(WINDOW_MARGIN_S))
    }

    fn hear_next(&mut self, recording: &[f32]) -> Result<(), MeasureError> {
        let latency = self.latency(recording)?;
        let rate = self.seq.sample_rate;
        let speaker = self.heard.len();
        let (id, is_lfe) = self.seq.speakers[speaker].clone();
        let not_heard = || MeasureError::BarelyHeard {
            speaker_id: id.clone(),
        };

        let base = self.base(latency);
        let steps = self.seq.steps_of(speaker);
        let responses: Vec<Vec<f32>> = steps
            .clone()
            .map(|step| self.step_response(recording, step, base))
            .collect();
        let (peak, _) = responses
            .iter()
            .filter_map(|ir| clearest_peak(ir))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or_else(not_heard)?;
        // From here on only the part around the arrival matters.
        let crop = peak.saturating_sub(ms(50.0, rate));
        let len = ms(50.0 + WINDOW_MS + 50.0, rate);
        let sweeps: Vec<Vec<f32>> = responses.iter().map(|ir| cut(ir, crop, len)).collect();
        let at = |i: usize| self.seq.starts[steps.start + i];

        let level = |ir: &[f32]| analyze_ir(ir, rate, level_band(is_lfe)).map(|a| a.level_db);
        let quiet = self.room_noise(recording, latency, speaker);

        // Every two sweeps, lined up. What still differs is noise.
        let mut pairs = Vec::new();
        for i in 0..sweeps.len() {
            for j in i + 1..sweeps.len() {
                let gap = (at(j) - at(i)) as f64;
                let lag = lag_between(&sweeps[i], &sweeps[j], (gap * MAX_DRIFT) as usize + 2);
                let noise = difference(&sweeps[i], &sweeps[j], lag, peak - crop, rate);
                let loud = level(&sweeps[i]).ok_or_else(not_heard)?;
                let agreement = worst_snr(&band_snr(loud, &noise), is_lfe);
                pairs.push(Pair {
                    sweeps: (i, j),
                    lag,
                    noise,
                    agreement,
                });
            }
        }
        // The two that agree best are taken to be right.
        let best = pairs
            .iter()
            .max_by(|a, b| a.agreement.total_cmp(&b.agreement));
        let reference = best.map_or(0, |p| p.sweeps.0);
        let kept: Vec<&Pair> = best.map_or(Vec::new(), |best| {
            let enough = (best.agreement - OUTLIER_DB).min(GOOD_AGREEMENT_DB);
            let agrees = |k: usize| {
                pairs
                    .iter()
                    .filter(|p| p.is_between(k, best.sweeps.0) || p.is_between(k, best.sweeps.1))
                    .any(|p| p.agreement >= enough)
            };
            pairs
                .iter()
                .filter(|p| p.other(reference).is_some_and(agrees))
                .collect()
        });

        let used = kept.len() + 1;
        let mut average = sweeps[reference].clone();
        let mut lags = Vec::new();
        for pair in &kept {
            let other = pair.other(reference).unwrap_or(reference);
            let (lag, gap) = if other > reference {
                (pair.lag, (at(other) - at(reference)) as f64)
            } else {
                (-pair.lag, -((at(reference) - at(other)) as f64))
            };
            for (a, x) in average.iter_mut().zip(advanced(&sweeps[other], lag)) {
                *a += x;
            }
            lags.push((gap, lag));
        }
        average.iter_mut().for_each(|x| *x /= used as f32);

        let analysis = analyze_ir(&average, rate, level_band(is_lfe)).ok_or_else(not_heard)?;
        // Averaging lowers the noise of one sweep.
        let averaged = |mut noise: Response| {
            let gain = 10.0 * (used as f64).log10();
            noise.db.iter_mut().for_each(|db| *db -= gain);
            band_snr(analysis.level_db, &noise)
        };
        let before = quiet.map(averaged).unwrap_or_default();
        check_steady_noise(&id, is_lfe, &before)?;
        let during = mean_response(kept.iter().map(|p| &p.noise))
            .map(averaged)
            .unwrap_or_default();
        if worst_snr(&during, is_lfe) < MIN_SNR_DB {
            return Err(MeasureError::Unsteady { speaker_id: id });
        }
        let bands = match (before.is_empty(), during.is_empty()) {
            (true, _) => during,
            (_, true) => before,
            _ => before
                .iter()
                .zip(&during)
                .map(|(a, b)| BandSnr {
                    snr_db: a.snr_db.min(b.snr_db),
                    ..*a
                })
                .collect(),
        };

        self.heard.push(Heard {
            from: base + crop,
            reference,
            snr_db: peak_over_noise(&average, &analysis, rate),
            average,
            analysis,
            bands,
            used,
            lags,
        });
        Ok(())
    }

    /// What the room's noise before `speaker` adds to one measured response.
    fn room_noise(&self, recording: &[f32], latency: usize, speaker: usize) -> Option<Response> {
        let rate = self.seq.sample_rate;
        // Not the last decay of the speaker before, nor this one's sweep.
        let end = self.seq.starts[self.seq.steps_of(speaker).start] as usize + latency;
        let len = (self.seq.noise_frames as usize).checked_sub(self.secs(0.15))?;
        let end = end.checked_sub(self.secs(0.05))?.min(recording.len());
        let part = &recording[end.checked_sub(len)?..end];
        let quarter = part.len() / 4;
        if quarter < self.secs(0.1) {
            return None;
        }

        let n = (quarter + self.seq.sweep.len()).next_power_of_two();
        let mut planner = FftPlanner::new();
        let unsweep = inverse_sweep(&self.seq.sweep, n, &mut planner);
        let hann: Vec<f64> = (0..quarter)
            .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / quarter as f64).cos())
            .collect();
        let energy: f64 = hann.iter().map(|w| w * w).sum();
        // Of the noise spread over the whole recording of a sweep, the
        // response's window lets this much through.
        let kept: f64 = fade_out(ms(WINDOW_MS, rate)).map(|w| w * w).sum();
        let mut quarters: Vec<Response> = part
            .chunks_exact(quarter)
            .take(4)
            .map(|x| {
                let x: Vec<f32> = x.iter().zip(&hann).map(|(x, w)| x * *w as f32).collect();
                let power: Vec<f64> = spectrum(&x, n, &mut planner)[..n / 2 + 1]
                    .iter()
                    .zip(&unsweep)
                    .map(|(x, u)| (x * u).norm_sqr() * kept / energy)
                    .collect();
                smooth(&power, rate, SMOOTHING, POINTS_PER_OCTAVE)
            })
            .collect();
        // The median, so that a click in one quarter doesn't count.
        let mut noise = quarters.pop()?;
        for (i, db) in noise.db.iter_mut().enumerate() {
            let mut all = [*db, quarters[0].db[i], quarters[1].db[i], quarters[2].db[i]];
            all.sort_by(f64::total_cmp);
            *db = (all[1] + all[2]) / 2.0;
        }
        Some(noise)
    }

    /// Put the speakers on one time axis, without the clock's drift.
    fn solve(self, recording: &[f32]) -> Result<SequenceAnalysis, MeasureError> {
        let seq = &self.seq;
        let rate = seq.sample_rate;
        let mut warnings = Vec::new();

        // The first speaker once more: has anything changed?
        let first = &self.heard[0];
        let check = seq.starts.len() - 1;
        let start = seq.starts[first.reference];
        let ir = self.step_response(recording, check, first.from);
        let again = cut(&ir, 0, first.average.len());
        let gap = (seq.starts[check] - start) as f64;
        let lag = lag_between(&first.average, &again, ms(50.0, rate));
        let is_lfe = seq.speakers[0].1;
        let level =
            analyze_ir(&again, rate, level_band(is_lfe)).map_or(f64::NEG_INFINITY, |a| a.level_db);
        let peak = (first.analysis.arrival_s * rate as f64) as usize;
        let noise = difference(&first.average, &again, lag, peak, rate);
        let agreement = worst_snr(&band_snr(first.analysis.level_db, &noise), is_lfe);
        let louder = level - first.analysis.level_db;
        if louder.abs() > 3.0 {
            warnings.push(format!(
                "the first speaker measured {louder:.1} dB louder the second time; was there \
                 noise, or did the microphone move?"
            ));
        } else if agreement < MIN_SNR_DB {
            warnings.push(
                "the first speaker sounded different at the end; was there noise, or did the \
                 microphone move?"
                    .into(),
            );
        }

        // Every speaker's repeated sweeps show the drift too.
        let mut lags: Vec<(f64, f64)> = self.heard.iter().flat_map(|h| h.lags.clone()).collect();
        if agreement >= MIN_SNR_DB || lags.is_empty() {
            lags.push((gap, lag));
        }
        let mut drift = lags.iter().map(|(gap, lag)| gap * lag).sum::<f64>()
            / lags.iter().map(|(gap, _)| gap * gap).sum::<f64>();
        if !drift.is_finite() || drift.abs() > MAX_DRIFT {
            warnings.push(format!(
                "the first speaker's sweeps arrived {:.1} ms apart; timing is not corrected for \
                 clock drift",
                lag / rate as f64 * 1000.0
            ));
            drift = 0.0;
        }

        let loudest = self
            .heard
            .iter()
            .map(|h| h.analysis.level_db)
            .fold(f64::NEG_INFINITY, f64::max);
        let mut measurements = Vec::with_capacity(self.heard.len());
        for (i, (h, (id, is_lfe))) in self.heard.iter().zip(&seq.speakers).enumerate() {
            let mut analysis = h.analysis.clone();
            // With bands, a speaker lost in the noise didn't get this far.
            let lost = h.bands.is_empty() && h.snr_db.is_some_and(|s| s < 20.0);
            if lost || analysis.level_db < loudest - 40.0 {
                warnings.push(format!(
                    "speaker {id} is barely above the noise; check that it is connected and on"
                ));
            }
            let start = seq.starts[seq.steps_of(i).start + h.reference];
            let late = drift * (start - seq.starts[0]) as f64;
            let shift = (h.from as f64 - late) / rate as f64;
            analysis.arrival_s += shift;
            analysis.direct_s += shift;
            measurements.push(SpeakerMeasurement {
                speaker_id: id.clone(),
                is_lfe: *is_lfe,
                analysis,
            });
        }
        Ok(SequenceAnalysis {
            measurements,
            drift_ppm: drift * 1e6,
            snr_db: self.heard.iter().map(|h| h.snr_db).collect(),
            sweeps_used: self.heard.iter().map(|h| h.used).collect(),
            bands: self.heard.into_iter().map(|h| h.bands).collect(),
            warnings,
        })
    }
}

/// More than any two audio clocks differ.
const MAX_DRIFT: f64 = 1e-3;

/// Two sweeps of one speaker, compared.
struct Pair {
    sweeps: (usize, usize),
    /// How much later the second arrived than it was played, in samples.
    lag: f64,
    /// What one of them has of noise, as a response.
    noise: Response,
    /// The speaker's level over that, in the worst band.
    agreement: f64,
}

impl Pair {
    fn other(&self, sweep: usize) -> Option<usize> {
        match self.sweeps {
            (a, b) if a == sweep => Some(b),
            (a, b) if b == sweep => Some(a),
            _ => None,
        }
    }

    fn is_between(&self, a: usize, b: usize) -> bool {
        self.other(a) == Some(b)
    }
}

/// The peak of `ir`, and how far it stands out from the rest.
fn clearest_peak(ir: &[f32]) -> Option<(usize, f64)> {
    let peak = peak_position(ir)? as usize;
    let power = ir.iter().map(|&x| (x * x) as f64).sum::<f64>();
    let top = ir[peak] as f64;
    Some((peak, top * top / power))
}

/// `len` samples of `x` from `from`, with silence after its end.
fn cut(x: &[f32], from: usize, len: usize) -> Vec<f32> {
    let from = from.min(x.len());
    let mut part = x[from..x.len().min(from + len)].to_vec();
    part.resize(len, 0.0);
    part
}

/// How many samples later (at most `max` either way) `b` has what `a` has,
/// between samples: where their cross-correlation is largest.
fn lag_between(a: &[f32], b: &[f32], max: usize) -> f64 {
    let n = (a.len() + b.len()).next_power_of_two();
    let mut planner = FftPlanner::new();
    let fa = spectrum(a, n, &mut planner);
    let mut cross = spectrum(b, n, &mut planner);
    for (b, a) in cross.iter_mut().zip(&fa) {
        *b *= a.conj();
    }
    let correlation = inverse(cross.clone(), n, &mut planner);
    let max = max.min(n / 2 - 1) as isize;
    let whole = (-max..=max)
        .max_by(|&x, &y| {
            let at = |lag: isize| correlation[lag.rem_euclid(n as isize) as usize];
            at(x).total_cmp(&at(y))
        })
        .unwrap_or(0) as f64;
    // Newton's method on the correlation, which its spectrum gives anywhere.
    let mut lag = whole;
    for _ in 0..4 {
        let (mut slope, mut curve) = (0.0, 0.0);
        for (k, c) in cross[..n / 2].iter().enumerate() {
            let w = std::f64::consts::TAU * k as f64 / n as f64;
            let v = c * Complex::cis(w * lag);
            slope -= w * v.im;
            curve -= w * w * v.re;
        }
        if curve >= 0.0 {
            return whole;
        }
        lag -= slope / curve;
    }
    if (lag - whole).abs() <= 1.0 {
        lag
    } else {
        whole
    }
}

/// `x`, `lag` samples earlier.
fn advanced(x: &[f32], lag: f64) -> Vec<f32> {
    let n = (x.len() * 2).next_power_of_two();
    let mut planner = FftPlanner::new();
    let mut fx = spectrum(x, n, &mut planner);
    for k in 1..n / 2 {
        let turn = Complex::cis(std::f64::consts::TAU * k as f64 / n as f64 * lag);
        fx[k] *= turn;
        fx[n - k] *= turn.conj();
    }
    fx[n / 2] *= (std::f64::consts::PI * lag).cos();
    inverse(fx, x.len(), &mut planner)
}

/// The noise in one of two sweeps, from what differs between them once `b`
/// is `lag` samples earlier: the noise of both, so twice the power of one's.
fn difference(a: &[f32], b: &[f32], lag: f64, peak: usize, sample_rate: u32) -> Response {
    let rest: Vec<f32> = a
        .iter()
        .zip(advanced(b, lag))
        .map(|(a, b)| (a - b) * std::f32::consts::FRAC_1_SQRT_2)
        .collect();
    windowed_response(&rest, peak, sample_rate)
}

/// Mean power of several responses on the same grid.
fn mean_response<'a>(responses: impl ExactSizeIterator<Item = &'a Response>) -> Option<Response> {
    let count = responses.len() as f64;
    let mut sum: Option<Response> = None;
    for r in responses {
        let power = r.db.iter().map(|db| 10f64.powf(db / 10.0));
        match &mut sum {
            Some(sum) => sum.db.iter_mut().zip(power).for_each(|(s, p)| *s += p),
            None => {
                sum = Some(Response {
                    freqs: r.freqs.clone(),
                    db: power.collect(),
                })
            }
        }
    }
    let mut mean = sum?;
    mean.db
        .iter_mut()
        .for_each(|p| *p = 10.0 * (*p / count).log10());
    Some(mean)
}

/// The impulse's peak over the noise before it, if there is enough of it.
fn peak_over_noise(ir: &[f32], analysis: &ImpulseAnalysis, sample_rate: u32) -> Option<f64> {
    let peak = analysis.arrival_s * sample_rate as f64;
    let quiet = &ir[..(peak as usize).saturating_sub(ms(5.0, sample_rate))];
    (quiet.len() >= ms(10.0, sample_rate)).then(|| {
        let noise =
            (quiet.iter().map(|&x| (x * x) as f64).sum::<f64>() / quiet.len() as f64).sqrt();
        20.0 * (ir[peak.round() as usize].abs() as f64 / noise.max(1e-12)).log10()
    })
}
