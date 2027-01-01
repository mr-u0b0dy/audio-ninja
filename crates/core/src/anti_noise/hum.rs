// SPDX-License-Identifier: Apache-2.0

//! Finding steady tones in what a microphone hears.

use std::f64::consts::TAU;

use rustfft::num_complex::{Complex32, Complex64};
use rustfft::FftPlanner;

use super::{HIGHEST_HZ, LOWEST_HZ, MOST_TONES, RATE};

/// Samples that are looked at: 4.1 s.
pub(super) const WINDOW: usize = 4096;
/// Stretches in which a tone has to be the same.
const PARTS: usize = 8;
/// A tone stands out of what is around it by this much, 18 dB. Chance alone
/// makes about 10 dB.
const STANDS_OUT: f32 = 8.0;
/// What is around it: this far to either side.
const AROUND_HZ: f64 = 10.0;
/// Tones closer than this can't be told apart fast enough.
const APART_HZ: f64 = 10.0;
/// A tone this much weaker than the strongest doesn't matter: 20 dB.
const MATTERS: f64 = 0.1;
/// Weaker than this, of full scale, is nothing: −94 dB.
const FAINTEST: f64 = 2e-5;
/// How much weaker than in its loudest part a tone may be in its weakest.
const STEADY: f64 = 0.55;
/// How well the phases of its parts have to agree, of 1.
const COHERENT: f64 = 0.92;

/// A steady tone: its frequency, and its amplitude at the microphone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hum {
    pub hz: f64,
    pub amplitude: f64,
}

/// The tone at `hz` in `samples`, as amplitude and phase at the first of them.
fn tone_in(samples: &[f32], hz: f64) -> Complex64 {
    let n = samples.len() as f64;
    let turn = Complex64::from_polar(1.0, -TAU * hz / f64::from(RATE));
    let mut at = Complex64::new(1.0, 0.0);
    let mut sum = Complex64::new(0.0, 0.0);
    for (i, x) in samples.iter().enumerate() {
        sum += at * f64::from(*x) * hann(i, n);
        at *= turn;
    }
    sum * 4.0 / n
}

fn hann(i: usize, n: f64) -> f64 {
    0.5 - 0.5 * (TAU * (i as f64 + 0.5) / n).cos()
}

/// The steady tones in the last [`WINDOW`] samples, the strongest first.
pub(super) fn find(samples: &[f32]) -> Vec<Hum> {
    let Some(from) = samples.len().checked_sub(WINDOW) else {
        return Vec::new();
    };
    let samples = &samples[from..];
    let n = WINDOW as f64;
    let weigh = |(i, x): (usize, &f32)| Complex32::new(*x * hann(i, n) as f32, 0.0);
    let mut bins: Vec<Complex32> = samples.iter().enumerate().map(weigh).collect();
    FftPlanner::new()
        .plan_fft_forward(WINDOW)
        .process(&mut bins);
    let level: Vec<f32> = bins[..WINDOW / 2].iter().map(|b| b.norm()).collect();
    let bin_hz = f64::from(RATE) / n;
    let bin = |hz: f64| (hz / bin_hz).round() as usize;
    let around = bin(AROUND_HZ);

    let mut found = Vec::new();
    for b in bin(LOWEST_HZ)..=bin(HIGHEST_HZ) {
        if level[b] < level[b - 1] || level[b] <= level[b + 1] {
            continue;
        }
        let mut near = level[b.saturating_sub(around)..b + around].to_vec();
        let middle = near.len() / 2;
        let (_, usual, _) = near.select_nth_unstable_by(middle, f32::total_cmp);
        if level[b] < STANDS_OUT * *usual {
            continue;
        }
        found.extend(steady(samples, b as f64 * bin_hz));
    }
    found.sort_by(|a: &Hum, b| b.amplitude.total_cmp(&a.amplitude));
    let strongest = found.first().map_or(0.0, |h| h.amplitude);
    let mut tones: Vec<Hum> = Vec::new();
    for hum in found {
        let apart = tones.iter().all(|t| (t.hz - hum.hz).abs() >= APART_HZ);
        let matters = hum.amplitude >= (strongest * MATTERS).max(FAINTEST);
        if apart && matters && tones.len() < MOST_TONES {
            tones.push(hum);
        }
    }
    tones
}

/// The tone near `hz`, if it is the same all the time.
fn steady(samples: &[f32], hz: f64) -> Option<Hum> {
    // How its phase moves between the halves tells the frequency better than
    // the spectrum does.
    let half = WINDOW / 2;
    let moved = tone_in(&samples[half..], hz)
        * Complex64::from_polar(1.0, -TAU * hz * half as f64 / f64::from(RATE));
    let off = (moved * tone_in(&samples[..half], hz).conj()).arg();
    let hz = hz + off / TAU * f64::from(RATE) / half as f64;
    let length = WINDOW / PARTS;
    let part = |i: usize| {
        let from = i * length;
        let back = Complex64::from_polar(1.0, -TAU * hz * from as f64 / f64::from(RATE));
        tone_in(&samples[from..from + length], hz) * back
    };
    let parts: Vec<Complex64> = (0..PARTS).map(part).collect();
    let levels = parts.iter().map(|p| p.norm());
    let (low, high) = levels.clone().fold((f64::MAX, 0.0f64), |(low, high), l| {
        (low.min(l), high.max(l))
    });
    let together = parts.iter().sum::<Complex64>().norm() / levels.sum::<f64>();
    let same = low >= STEADY * high && together >= COHERENT;
    let inside = (LOWEST_HZ..=HIGHEST_HZ).contains(&hz);
    (same && inside).then(|| Hum {
        hz,
        amplitude: tone_in(samples, hz).norm(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: u32) -> impl FnMut() -> f32 {
        let mut x = seed;
        move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 * 2.0 - 1.0
        }
    }

    fn room(of: impl Fn(f64) -> f64, hiss: f32) -> Vec<Hum> {
        let mut noise = noise(3);
        let sample = |i| of(f64::from(i) / f64::from(RATE)) as f32 + hiss * noise();
        find(&(0..WINDOW as i32 + 9).map(sample).collect::<Vec<_>>())
    }

    #[test]
    fn test_steady_tones_are_found_with_their_frequency() {
        let tone = |t: f64, hz: f64| (TAU * hz * t).sin();
        let hum = room(
            |t| 0.01 * tone(t, 59.93) + 0.004 * tone(t, 119.86) + 0.0002 * tone(t, 90.0),
            0.005,
        );
        assert_eq!(hum.len(), 2, "{hum:?}");
        assert!((hum[0].hz - 59.93).abs() < 0.01, "{hum:?}");
        assert!((hum[1].hz - 119.86).abs() < 0.01, "{hum:?}");
        assert!((hum[0].amplitude - 0.01).abs() < 0.0005, "{hum:?}");
    }

    #[test]
    fn test_what_is_not_a_steady_hum_is_left_alone() {
        let tone = |t: f64, hz: f64| 0.01 * (TAU * hz * t).sin();
        assert_eq!(room(|_| 0.0, 0.01), []);
        assert_eq!(room(|_| 0.0, 0.0), []);
        // A note that stops, one that slides, one that beats, and two that
        // are too high or too low.
        assert_eq!(
            room(|t| if t < 2.5 { tone(t, 82.0) } else { 0.0 }, 1e-4),
            []
        );
        assert_eq!(room(|t| tone(t, 80.0 + t), 1e-4), []);
        assert_eq!(room(|t| tone(t, 50.0) + tone(t, 50.6), 1e-4), []);
        assert_eq!(room(|t| tone(t, 250.0) + tone(t, 20.0), 1e-4), []);
    }
}
