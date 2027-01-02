// SPDX-License-Identifier: Apache-2.0

//! Sample-rate conversion by band-limited interpolation: a Kaiser-windowed
//! sinc kernel, tabulated and linearly interpolated between table points.
//!
//! The conversion is aligned: output frame `n` is the input signal at time
//! `n · from / to`, so it adds no delay and file positions convert by the
//! rate ratio alone. Blocks may be any size; the output is the same however
//! the input is split.

use crate::AudioBlock;

/// Kernel half-width in zero crossings of the cutoff.
const ZERO_CROSSINGS: usize = 32;
/// Table points per zero crossing.
const RESOLUTION: usize = 512;
/// Kaiser window β: about 90 dB stopband attenuation.
const KAISER_BETA: f64 = 9.0;
/// Cutoff as a fraction of the lower Nyquist frequency: the transition band
/// sits just below it (20.9 kHz for 44.1 kHz).
const CUTOFF: f64 = 0.95;
/// Ratios with at most this many fractional positions get a weight table
/// per position (all the common rate pairs: 44.1 → 48 kHz has 160).
const MAX_PHASES: u64 = 4096;

pub struct Resampler {
    from: u32,
    to: u32,
    channels: usize,
    /// Input frames per output frame, as a reduced fraction `step / den`.
    step: u64,
    den: u64,
    /// Kernel samples at `RESOLUTION` per zero crossing, from 0 outward.
    table: Vec<f32>,
    /// Input frames per zero crossing (≥ 1 when downsampling).
    spacing: f64,
    /// Kernel half-width in input frames.
    half: usize,
    /// Buffered input per channel; `buf[c][0]` is input frame `base`.
    buf: Vec<Vec<f32>>,
    base: i64,
    /// Next output's input position: `pos + frac / den`.
    pos: i64,
    frac: u64,
    /// Input frames received since the last reset.
    fed: u64,
    weights: Vec<f32>,
    /// Precomputed weights, `2 · half` per fractional position, when there
    /// are few enough positions.
    bank: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32, channels: usize) -> Self {
        assert!(from > 0 && to > 0, "sample rates must be positive");
        let g = gcd(from as u64, to as u64);
        let ratio = to as f64 / from as f64;
        // Downsampling narrows the kernel's passband (and widens it in time).
        let cutoff = CUTOFF * ratio.min(1.0);
        let spacing = 1.0 / cutoff;
        let half = (ZERO_CROSSINGS as f64 * spacing).ceil() as usize;
        let n = ZERO_CROSSINGS * RESOLUTION;
        let i0_beta = bessel_i0(KAISER_BETA);
        let mut table: Vec<f32> = (0..=n + 1)
            .map(|i| {
                let x = i as f64 / RESOLUTION as f64; // zero crossings from centre
                if x >= ZERO_CROSSINGS as f64 {
                    return 0.0;
                }
                let sinc = if i == 0 {
                    1.0
                } else {
                    (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
                };
                let r = x / ZERO_CROSSINGS as f64;
                let window = bessel_i0(KAISER_BETA * (1.0 - r * r).sqrt()) / i0_beta;
                (cutoff * sinc * window) as f32
            })
            .collect();
        table.push(0.0);
        let mut r = Self {
            from,
            to,
            channels,
            step: from as u64 / g,
            den: to as u64 / g,
            table,
            spacing,
            half,
            buf: vec![Vec::new(); channels],
            base: 0,
            pos: 0,
            frac: 0,
            fed: 0,
            weights: Vec::with_capacity(2 * half),
            bank: Vec::new(),
        };
        if r.den <= MAX_PHASES {
            let mut bank = Vec::with_capacity(r.den as usize * 2 * half);
            for p in 0..r.den {
                r.frac = p;
                r.compute_weights();
                bank.extend_from_slice(&r.weights);
            }
            r.bank = bank;
        }
        r.reset();
        r
    }

    pub fn from_rate(&self) -> u32 {
        self.from
    }

    pub fn to_rate(&self) -> u32 {
        self.to
    }

    /// Input frames that it holds back until the next block.
    pub fn half_width(&self) -> usize {
        self.half
    }

    /// Forget all input, as after a seek. Input before the next block is
    /// taken as silence.
    pub fn reset(&mut self) {
        for b in &mut self.buf {
            b.clear();
            b.resize(self.half, 0.0);
        }
        self.base = -(self.half as i64);
        self.pos = 0;
        self.frac = 0;
        self.fed = 0;
    }

    /// Output frames for `frames` input frames, from a reset (rounded up).
    pub fn output_len(&self, frames: u64) -> u64 {
        (frames as u128 * self.to as u128).div_ceil(self.from as u128) as u64
    }

    /// Output frames still to come from before the input frame that arrives
    /// `more` frames from now.
    pub fn due(&self, more: u64) -> u64 {
        let input = (self.fed + more) as i128 - self.pos as i128;
        let ahead = input * self.den as i128 - self.frac as i128;
        u64::try_from(ahead).unwrap_or(0).div_ceil(self.step.max(1))
    }

    /// Convert one block; returns what can be computed so far (the last
    /// `half` input frames wait for the next block or `flush`).
    pub fn process(&mut self, block: &AudioBlock) -> AudioBlock {
        assert_eq!(block.channels.len(), self.channels, "channel count");
        let frames = block.channels.first().map_or(0, Vec::len);
        for (b, c) in self.buf.iter_mut().zip(&block.channels) {
            b.extend_from_slice(c);
        }
        self.fed += frames as u64;
        self.run(None)
    }

    /// The rest of the output, taking the input after the last block as
    /// silence. Call at end of stream; `reset` before reuse.
    pub fn flush(&mut self) -> AudioBlock {
        for b in &mut self.buf {
            b.resize(b.len() + self.half + 1, 0.0);
        }
        self.run(Some(self.fed as i64))
    }

    fn run(&mut self, end: Option<i64>) -> AudioBlock {
        let avail_end = self.base + self.buf.first().map_or(0, Vec::len) as i64;
        let half = self.half as i64;
        let mut out = vec![Vec::new(); self.channels];
        // Output n needs input frames pos - half + 1 ..= pos + half.
        let taps = 2 * self.half;
        while self.pos + half < avail_end && end.is_none_or(|e| self.pos < e) {
            let weights = if self.bank.is_empty() {
                self.compute_weights();
                &self.weights[..]
            } else {
                let at = self.frac as usize * taps;
                &self.bank[at..at + taps]
            };
            let start = (self.pos - half + 1 - self.base) as usize;
            for (o, b) in out.iter_mut().zip(&self.buf) {
                o.push(dot(&b[start..start + taps], weights));
            }
            self.frac += self.step;
            self.pos += (self.frac / self.den) as i64;
            self.frac %= self.den;
        }
        // Keep what later outputs still need.
        let keep_from = (self.pos - half + 1).max(self.base);
        let drop = (keep_from - self.base) as usize;
        if drop > 0 {
            for b in &mut self.buf {
                b.drain(..drop.min(b.len()));
            }
            self.base = keep_from;
        }
        AudioBlock {
            sample_rate: self.to,
            channels: out,
        }
    }

    /// Kernel weights for taps `pos - half + 1 ..= pos + half` at the
    /// current fractional position.
    fn compute_weights(&mut self) {
        self.weights.clear();
        let frac = self.frac as f64 / self.den as f64;
        let half = self.half as i64;
        let scale = RESOLUTION as f64 / self.spacing;
        for j in (-half + 1)..=half {
            // Distance from the output's time to this input frame, in table points.
            let d = ((j as f64 - frac).abs() * scale).min((ZERO_CROSSINGS * RESOLUTION) as f64);
            let i = d as usize;
            let t = (d - i as f64) as f32;
            self.weights
                .push(self.table[i] + t * (self.table[i + 1] - self.table[i]));
        }
    }
}

/// Dot product in four lanes (which the compiler vectorizes).
fn dot(x: &[f32], w: &[f32]) -> f32 {
    let mut acc = [0.0f32; 4];
    let (xc, xr) = x.split_at(x.len() / 4 * 4);
    let (wc, wr) = w.split_at(xc.len());
    for (a, b) in xc.as_chunks::<4>().0.iter().zip(wc.as_chunks::<4>().0) {
        for k in 0..4 {
            acc[k] += a[k] * b[k];
        }
    }
    let tail: f32 = xr.iter().zip(wr).map(|(a, b)| a * b).sum();
    (acc[0] + acc[1]) + (acc[2] + acc[3]) + tail
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Modified Bessel function of the first kind, order 0 (series).
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..64 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-16 {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gcd_and_lengths() {
        assert_eq!(gcd(44_100, 48_000), 300);
        let r = Resampler::new(44_100, 48_000, 1);
        assert_eq!((r.step, r.den), (147, 160));
        assert_eq!(r.output_len(44_100), 48_000);
        assert_eq!(r.output_len(1), 2);
    }

    #[test]
    fn test_bank_matches_computed_weights() {
        let mut r = Resampler::new(44_100, 48_000, 1);
        let taps = 2 * r.half;
        assert_eq!(r.bank.len(), 160 * taps);
        for p in [0, 1, 77, 159] {
            r.frac = p;
            r.compute_weights();
            assert_eq!(
                &r.bank[p as usize * taps..(p as usize + 1) * taps],
                &r.weights[..]
            );
        }
        // An odd ratio has too many positions for a table.
        assert!(Resampler::new(44_100, 47_993, 1).bank.is_empty());
    }

    #[test]
    fn test_kernel_peak_and_zeros() {
        let r = Resampler::new(48_000, 48_000, 1);
        assert!((r.table[0] - CUTOFF as f32).abs() < 1e-6);
        assert!(r.table[RESOLUTION].abs() < 1e-6, "zero at one crossing");
        assert_eq!(*r.table.last().unwrap(), 0.0);
    }
}
