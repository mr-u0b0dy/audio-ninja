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
    let fs = spectrum(sweep, n, &mut planner);
    let max_power = fs.iter().map(|c| c.norm_sqr()).fold(0.0, f64::max);
    for (r, s) in fr.iter_mut().zip(&fs) {
        let power = s.norm_sqr();
        let eps = if power > max_power * 1e-4 {
            max_power * 1e-9
        } else {
            max_power * 1e-2
        };
        *r = *r * s.conj() / (power + eps);
    }
    inverse(fr, ir_len, &mut planner)
}

/// Where the impulse response peaks, in samples, between samples
/// (parabolic interpolation of the largest magnitude).
pub fn peak_position(ir: &[f32]) -> Option<f64> {
    let (i, &v) = ir
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
    if v == 0.0 {
        return None;
    }
    if i == 0 || i + 1 >= ir.len() {
        return Some(i as f64);
    }
    let (a, b, c) = (
        ir[i - 1].abs() as f64,
        ir[i].abs() as f64,
        ir[i + 1].abs() as f64,
    );
    let den = a - 2.0 * b + c;
    if den.abs() < 1e-12 {
        return Some(i as f64);
    }
    Some(i as f64 + (0.5 * (a - c) / den).clamp(-0.5, 0.5))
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
    let bin_hz = sample_rate as f64 / n as f64;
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
    let ms = |m: f64| (sample_rate as f64 * m / 1000.0) as usize;
    let start = (peak as usize).saturating_sub(ms(2.0));
    let len = (ir.len() - start).min(ms(300.0));
    let mut window = ir[start..start + len].to_vec();
    // Fade out the last quarter so the cut does not ring.
    let fade = len / 4;
    for i in 0..fade {
        let w = 0.5 * (1.0 + (std::f64::consts::PI * i as f64 / fade as f64).cos());
        window[len - fade + i] *= w as f32;
    }
    let response = smoothed_response(&window, sample_rate, 6.0, 24);
    Some(ImpulseAnalysis {
        arrival_s: peak / sample_rate as f64,
        level_db: response.band_level(level_band_hz),
        response,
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
/// The first speaker is played twice: if the recorder's clock runs at a
/// slightly different rate from the output's, its two arrivals differ and
/// the difference is removed from every speaker.
#[derive(Clone, Debug)]
pub struct SweepSequence {
    pub sample_rate: u32,
    /// The sweep at full scale, with short fades so it starts and stops
    /// without a click.
    pub sweep: Vec<f32>,
    /// Speaker id and whether it is the LFE, in measuring order.
    pub speakers: Vec<(String, bool)>,
    /// Start frame of each step: every speaker, then the first again.
    pub starts: Vec<u64>,
    pub total_frames: u64,
}

/// Silence kept before the window in which a speaker's arrival is looked for.
const WINDOW_MARGIN_S: f64 = 0.05;
const FADE_S: f64 = 0.005;

impl SweepSequence {
    /// `tail_seconds` of silence follow each sweep, for the room to decay.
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
        let steps = speakers.len() + usize::from(!speakers.is_empty());
        let starts: Vec<u64> = (0..steps as u64).map(|i| i * spacing).collect();
        Self {
            sample_rate,
            sweep,
            speakers,
            total_frames: steps as u64 * spacing,
            starts,
        }
    }

    /// Index into `speakers` of the speaker playing step `step`.
    pub fn step_speaker(&self, step: usize) -> usize {
        if step < self.speakers.len() {
            step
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

    /// The sweep at `level_db` below full scale.
    pub fn signal(&self, level_db: f64) -> Vec<f32> {
        let gain = 10f64.powf(level_db / 20.0) as f32;
        self.sweep.iter().map(|x| x * gain).collect()
    }

    fn spacing(&self) -> u64 {
        self.starts.get(1).copied().unwrap_or(self.total_frames)
    }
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
    pub warnings: Vec<String>,
}

/// Find every speaker of `seq` in `recording` (mono, at `seq.sample_rate`).
pub fn analyze_sequence(
    recording: &[f32],
    seq: &SweepSequence,
) -> Result<SequenceAnalysis, String> {
    let rate = seq.sample_rate;
    let secs = |s: f64| (s * rate as f64) as usize;
    let spacing = seq.spacing() as usize;
    if seq.speakers.is_empty() {
        return Err("no speakers to measure".into());
    }
    if recording.len() < seq.total_frames as usize {
        return Err(format!(
            "the recording is {:.1} s, shorter than the {:.1} s of sweeps",
            recording.len() as f64 / rate as f64,
            seq.total_frames as f64 / rate as f64
        ));
    }

    // When the first sweep arrived, from the start of the recording.
    let first_len = recording.len().min(spacing + secs(1.0));
    let first = deconvolve(&recording[..first_len], &seq.sweep, first_len);
    let latency = peak_position(&first[..spacing.min(first.len())])
        .ok_or("nothing was recorded: check the microphone")? as usize;

    let mut offsets = Vec::new();
    let mut analyses = Vec::new();
    let mut snr_db = Vec::new();
    for (step, &start) in seq.starts.iter().enumerate() {
        let (_, is_lfe) = &seq.speakers[seq.step_speaker(step)];
        let base = (start as usize + latency).saturating_sub(secs(WINDOW_MARGIN_S));
        let end = (base + spacing).min(recording.len());
        let ir = deconvolve(&recording[base..end], &seq.sweep, end - base);
        let band = if *is_lfe {
            LFE_LEVEL_BAND_HZ
        } else {
            MAIN_LEVEL_BAND_HZ
        };
        let analysis = analyze_ir(&ir, rate, band);
        let (offset, snr) = match &analysis {
            Some(a) => {
                let peak = a.arrival_s * rate as f64;
                let quiet = &ir[..(peak as usize).saturating_sub(secs(0.005))];
                let snr = (quiet.len() >= secs(0.01)).then(|| {
                    let noise = (quiet.iter().map(|&x| (x * x) as f64).sum::<f64>()
                        / quiet.len() as f64)
                        .sqrt();
                    20.0 * (ir[peak.round() as usize].abs() as f64 / noise.max(1e-12)).log10()
                });
                (base as f64 + peak - start as f64, snr)
            }
            None => (f64::NAN, None),
        };
        offsets.push(offset);
        analyses.push(analysis);
        snr_db.push(snr);
    }

    let mut warnings = Vec::new();
    let last = seq.starts.len() - 1;
    let span = (seq.starts[last] - seq.starts[0]) as f64;
    let mut drift = (offsets[last] - offsets[0]) / span;
    if !drift.is_finite() || drift.abs() > 1e-3 {
        warnings.push(format!(
            "the first speaker's two sweeps arrived {:.1} ms apart; timing is not corrected for \
             clock drift",
            (offsets[last] - offsets[0]) / rate as f64 * 1000.0
        ));
        drift = 0.0;
    }
    if let (Some(a), Some(b)) = (&analyses[0], &analyses[last]) {
        if (a.level_db - b.level_db).abs() > 3.0 {
            warnings.push(format!(
                "the first speaker measured {:.1} dB louder the second time; was there noise, or \
                 did the microphone move?",
                b.level_db - a.level_db
            ));
        }
    }

    let n = seq.speakers.len();
    let loudest = analyses[..n]
        .iter()
        .flatten()
        .map(|a| a.level_db)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut measurements = Vec::with_capacity(n);
    for (i, (id, is_lfe)) in seq.speakers.iter().enumerate() {
        let Some(mut analysis) = analyses[i].clone() else {
            return Err(format!("speaker {id} was not heard"));
        };
        if snr_db[i].is_some_and(|s| s < 20.0) || analysis.level_db < loudest - 40.0 {
            warnings.push(format!(
                "speaker {id} is barely above the noise; check that it is connected and on"
            ));
        }
        let corrected = offsets[i] - drift * (seq.starts[i] - seq.starts[0]) as f64;
        analysis.arrival_s = corrected / rate as f64;
        measurements.push(SpeakerMeasurement {
            speaker_id: id.clone(),
            is_lfe: *is_lfe,
            analysis,
        });
    }
    snr_db.truncate(n);
    Ok(SequenceAnalysis {
        measurements,
        drift_ppm: drift * 1e6,
        snr_db,
        warnings,
    })
}
