// SPDX-License-Identifier: Apache-2.0

//! Runs DeepFilterNet 3, a neural network that separates speech from noise
//! (H. Schröter et al., <https://github.com/Rikorose/DeepFilterNet>, MIT or
//! Apache-2.0; its weights are in `model/`, see the README there).
//!
//! The network looks at the sound's spectrum 100 times a second, in 32 bands
//! and in the 96 lowest bins. It answers with a level for each band, and for
//! those bins with a short filter over time, which also restores what lies
//! between the harmonics of a voice. The signal processing around it follows
//! the reference (`libDF`).
//!
//! One network serves all channels: it hears their sum, and what it decides is
//! done to each of them alike, so a stereo picture stays where it is.

use std::collections::VecDeque;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use tract_onnx::prelude::*;
use tract_pulse::internal::{PulsedModel, PulsedModelExt};

use super::{Network, HOP};

const FFT: usize = 2 * HOP;
const BINS: usize = FFT / 2 + 1;
/// Bands with one level each.
const BANDS: usize = 32;
/// Every band is at least this many bins wide.
const MIN_BAND_BINS: usize = 2;
/// Bins that are filtered over time, from the lowest up.
const FILTERED: usize = 96;
/// Frames that filter spans.
const ORDER: usize = 5;
/// Frames the network looks ahead: what it returns is for this many ago.
const AHEAD: usize = 2;
/// Channels inside the network's convolutions, and the width of what the
/// encoder hands to the decoders.
const WIDTH: usize = 64;
const EMBEDDED: usize = WIDTH * BANDS / 4;
/// Weight of the past in the running means that the features are measured
/// against: one second.
const KEEP: f32 = 0.99;
const ENCODER: &[u8] = include_bytes!("model/enc.onnx");
const LEVELS: &[u8] = include_bytes!("model/erb_dec.onnx");
const FILTER: &[u8] = include_bytes!("model/df_dec.onnx");

/// Frames from a sample going in to it coming out.
const DELAY: usize = HOP + AHEAD * HOP;

type Spectrum = Vec<Complex32>;

/// One channel's way into the spectrum and back.
struct Channel {
    /// The last [`HOP`] samples that came in.
    before: Vec<f32>,
    /// What the last frame adds to the next one.
    tail: Vec<f32>,
    /// The spectra of the last frames, the newest last.
    noisy: VecDeque<Spectrum>,
}

pub struct Strong {
    encoder: TypedSimpleState,
    levels: TypedSimpleState,
    filter: TypedSimpleState,
    channels: Vec<Channel>,
    /// The sum of the channels, for the network.
    mix_before: Vec<f32>,
    forward: Arc<dyn Fft<f32>>,
    backward: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buffer: Vec<Complex32>,
    scratch: Vec<Complex32>,
    /// How many bins each band has.
    bands: Vec<usize>,
    band_mean: Vec<f32>,
    bin_mean: Vec<f32>,
}

/// What the network decided for one frame.
struct Decision {
    /// One for each band.
    levels: TValue,
    /// By bin and frame, as pairs of real and imaginary part.
    filter: TValue,
}

impl Strong {
    /// Loads the network, which takes a moment: not for the audio thread.
    pub fn new(channels: usize) -> Result<Self, String> {
        let model = |bytes, inputs: &[(&str, &[usize])], outputs: &[&str]| {
            load(bytes, inputs, outputs).map_err(|e| format!("the noise model: {e:#}"))
        };
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(FFT);
        let backward = planner.plan_fft_inverse(FFT);
        let scratch = forward
            .get_inplace_scratch_len()
            .max(backward.get_inplace_scratch_len());
        let quarter = std::f64::consts::FRAC_PI_2;
        let mean = |from: f32, to: f32, n: usize| -> Vec<f32> {
            let step = (to - from) / (n - 1) as f32;
            (0..n).map(|i| from + i as f32 * step).collect()
        };
        Ok(Self {
            // A 0 stands for time, which the network gets one frame at a time.
            encoder: model(
                ENCODER,
                &[
                    ("feat_erb", &[1, 1, 0, BANDS]),
                    ("feat_spec", &[1, 2, 0, FILTERED]),
                ],
                &["e0", "e1", "e2", "e3", "emb", "c0", "lsnr"],
            )?,
            levels: model(
                LEVELS,
                &[
                    ("emb", &[1, 0, EMBEDDED]),
                    ("e3", &[1, WIDTH, 0, BANDS / 4]),
                    ("e2", &[1, WIDTH, 0, BANDS / 4]),
                    ("e1", &[1, WIDTH, 0, BANDS / 2]),
                    ("e0", &[1, WIDTH, 0, BANDS]),
                ],
                &["m"],
            )?,
            filter: model(
                FILTER,
                &[("emb", &[1, 0, EMBEDDED]), ("c0", &[1, WIDTH, 0, FILTERED])],
                &["coefs"],
            )?,
            channels: (0..channels.max(1))
                .map(|_| Channel {
                    before: vec![0.0; HOP],
                    tail: vec![0.0; HOP],
                    noisy: vec![vec![Complex32::default(); BINS]; ORDER].into(),
                })
                .collect(),
            mix_before: vec![0.0; HOP],
            forward,
            backward,
            window: (0..FFT)
                .map(|i| {
                    let s = (quarter * (i as f64 + 0.5) / HOP as f64).sin();
                    (quarter * s * s).sin() as f32
                })
                .collect(),
            buffer: vec![Complex32::default(); FFT],
            scratch: vec![Complex32::default(); scratch],
            bands: bands(),
            band_mean: mean(-60.0, -90.0, BANDS),
            bin_mean: mean(0.001, 0.0001, FILTERED),
        })
    }

    /// The spectrum of the last hop and this one.
    fn analyse(&mut self, before: &mut [f32], now: &[f32]) -> Spectrum {
        let samples = before.iter().chain(now).zip(&self.window);
        for (b, (x, w)) in self.buffer.iter_mut().zip(samples) {
            *b = Complex32::new(x * w, 0.0);
        }
        before.copy_from_slice(now);
        self.forward
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        let norm = 1.0 / FFT as f32;
        self.buffer[..BINS].iter().map(|x| x * norm).collect()
    }

    fn synthesise(&mut self, spectrum: &[Complex32], tail: &mut [f32], out: &mut [f32]) {
        self.buffer[..BINS].copy_from_slice(spectrum);
        for i in 1..HOP {
            self.buffer[FFT - i] = spectrum[i].conj();
        }
        self.backward
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        for i in 0..HOP {
            out[i] = self.buffer[i].re * self.window[i] + tail[i];
            tail[i] = self.buffer[HOP + i].re * self.window[HOP + i];
        }
    }

    fn decide(&mut self, heard: &[Complex32]) -> TractResult<Decision> {
        let mut at = 0;
        let mut by_band = [0.0f32; BANDS];
        for ((f, &n), mean) in by_band.iter_mut().zip(&self.bands).zip(&mut self.band_mean) {
            let power = heard[at..at + n].iter().map(|x| x.norm_sqr()).sum::<f32>() / n as f32;
            at += n;
            let db = 10.0 * (power + 1e-10).log10();
            *mean = db * (1.0 - KEEP) + *mean * KEEP;
            *f = (db - *mean) / 40.0;
        }
        let mut by_bin = [0.0f32; 2 * FILTERED];
        for (i, (x, mean)) in heard.iter().zip(&mut self.bin_mean).enumerate() {
            *mean = x.norm() * (1.0 - KEEP) + *mean * KEEP;
            let x = x / mean.sqrt();
            by_bin[i] = x.re;
            by_bin[FILTERED + i] = x.im;
        }

        let encoded = self.encoder.run(tvec!(
            Tensor::from_shape(&[1, 1, 1, BANDS], &by_band)?.into(),
            Tensor::from_shape(&[1, 2, 1, FILTERED], &by_bin)?.into()
        ))?;
        // The last output is its estimate of speech over noise. The reference
        // leaves parts of the network out by it to save time; what those parts
        // remember is then out of date, which cost 13 dB on its own example.
        let [e0, e1, e2, e3, embedded, c0, _] = &encoded[..] else {
            anyhow::bail!("{} outputs", encoded.len());
        };
        let mut levels = self.levels.run(tvec!(
            embedded.clone(),
            e3.clone(),
            e2.clone(),
            e1.clone(),
            e0.clone()
        ))?;
        let mut filter = self.filter.run(tvec!(embedded.clone(), c0.clone()))?;
        Ok(Decision {
            levels: levels.remove(0),
            filter: filter.remove(0),
        })
    }
}

impl Network for Strong {
    fn delay(&self) -> usize {
        DELAY
    }

    fn process(&mut self, frame: &mut [Vec<f32>]) {
        let scale = 1.0 / frame.len().max(1) as f32;
        let mut mix = vec![0.0f32; HOP];
        for ch in frame.iter() {
            for (m, x) in mix.iter_mut().zip(ch) {
                *m += x * scale;
            }
        }
        let mut before = std::mem::take(&mut self.mix_before);
        let heard = self.analyse(&mut before, &mix);
        self.mix_before = before;
        // The network can't fail on numbers. If it ever does, the sound stays as
        // it came.
        let decision = self.decide(&heard).ok();

        for i in 0..self.channels.len().min(frame.len()) {
            let mut before = std::mem::take(&mut self.channels[i].before);
            let spectrum = self.analyse(&mut before, &frame[i]);
            let ch = &mut self.channels[i];
            ch.before = before;
            ch.noisy.pop_front();
            ch.noisy.push_back(spectrum);
            let clean = match &decision {
                Some(d) => apply(&ch.noisy, d, &self.bands),
                None => ch.noisy[ORDER - 1 - AHEAD].clone(),
            };
            let mut tail = std::mem::take(&mut ch.tail);
            self.synthesise(&clean, &mut tail, &mut frame[i]);
            self.channels[i].tail = tail;
        }
    }
}

/// What is left of the frame [`AHEAD`] ago.
fn apply(noisy: &VecDeque<Spectrum>, decision: &Decision, bands: &[usize]) -> Spectrum {
    let mut clean = noisy[ORDER - 1 - AHEAD].clone();
    let per_bin = bands
        .iter()
        .zip(numbers(&decision.levels))
        .flat_map(|(&n, &level)| std::iter::repeat_n(level, n));
    for (x, level) in clean.iter_mut().zip(per_bin) {
        *x *= level;
    }
    let (pairs, _) = numbers(&decision.filter).as_chunks::<2>();
    let (filter, _) = pairs.as_chunks::<ORDER>();
    for (bin, taps) in filter.iter().take(FILTERED).enumerate() {
        clean[bin] = taps
            .iter()
            .zip(noisy)
            .map(|(&[re, im], frame)| frame[bin] * Complex32::new(re, im))
            .sum();
    }
    clean
}

fn numbers(value: &TValue) -> &[f32] {
    let plain = value.as_plain_ram();
    plain
        .and_then(|p| p.as_slice::<f32>().ok())
        .unwrap_or_default()
}

/// How many bins each band covers: equally wide on the ERB scale of hearing.
fn bands() -> Vec<usize> {
    let to_erb = |hz: f32| 9.265 * (hz / (24.7 * 9.265)).ln_1p();
    let to_hz = |erb: f32| 24.7 * 9.265 * ((erb / 9.265).exp() - 1.0);
    let bin_hz = super::RATE as f32 / FFT as f32;
    let step = to_erb(super::RATE as f32 / 2.0) / BANDS as f32;
    let (mut before, mut ahead) = (0i32, 0i32);
    let mut widths: Vec<usize> = (1..=BANDS)
        .map(|i| {
            let edge = (to_hz(i as f32 * step) / bin_hz).round() as i32;
            let width = edge - before - ahead;
            before = edge;
            ahead = (MIN_BAND_BINS as i32 - width).max(0);
            width.max(MIN_BAND_BINS as i32) as usize
        })
        .collect();
    let others: usize = widths[..BANDS - 1].iter().sum();
    widths[BANDS - 1] = BINS - others;
    widths
}

/// Read a part of the network, to be fed one frame at a time. Its state is
/// what it remembers of the sound.
fn load(
    mut bytes: &[u8],
    inputs: &[(&str, &[usize])],
    outputs: &[&str],
) -> TractResult<TypedSimpleState> {
    let mut model = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_read(&mut bytes)?;
    let time = model.symbols.sym("S");
    for (i, (_, shape)) in inputs.iter().enumerate() {
        let shape: TVec<TDim> = shape
            .iter()
            .map(|&n| {
                if n == 0 {
                    time.clone().into()
                } else {
                    n.into()
                }
            })
            .collect();
        model.set_input_fact(i, InferenceFact::dt_shape(f32::datum_type(), shape))?;
    }
    let mut model = model.with_input_names(inputs.iter().map(|(name, _)| *name))?;
    model.select_outputs_by_name(outputs)?;
    model.analyse(true)?;
    let mut model = model.into_typed()?;
    model.declutter()?;
    let streaming = PulsedModel::new(&model, time, &1.into())?;
    streaming
        .into_typed()?
        .into_optimized()?
        .into_runnable()?
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bands_cover_the_spectrum() {
        let bands = bands();
        assert_eq!(bands.len(), BANDS);
        assert_eq!(bands.iter().sum::<usize>(), BINS);
        assert!(bands.iter().all(|&n| n >= MIN_BAND_BINS));
        assert!(bands.windows(2).skip(8).all(|w| w[0] <= w[1]));
    }
}
