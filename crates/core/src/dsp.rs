// SPDX-License-Identifier: Apache-2.0

//! Filters: biquads for EQ and crossovers, and FIR taps.
//!
//! Coefficients follow Robert Bristow-Johnson's Audio EQ Cookbook, which gives
//! the formulas, not code.

#[derive(Clone, Debug, PartialEq)]
pub struct BiquadCoefficients {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BiquadFilter {
    pub coeffs: BiquadCoefficients,
    pub gain_db: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FirFilter {
    pub taps: Vec<f32>,
}

impl FirFilter {
    pub fn impulse(len: usize) -> Self {
        let mut taps = vec![0.0; len];
        if len > 0 {
            taps[0] = 1.0;
        }
        Self { taps }
    }
}

/// One peaking EQ band (RBJ Audio EQ Cookbook). `q` sets the bandwidth
/// between the frequencies where the gain is half of `gain_db`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PeqBand {
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl PeqBand {
    /// Normalised coefficients `[b0, b1, b2, a1, a2]` at `sample_rate`.
    /// Computed in f64: low bands at high rates need the precision.
    pub fn coefficients(&self, sample_rate: u32) -> [f64; 5] {
        let a = 10f64.powf(self.gain_db as f64 / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * self.freq_hz as f64 / sample_rate as f64;
        let alpha = w0.sin() / (2.0 * self.q as f64);
        let cos = w0.cos();
        let a0 = 1.0 + alpha / a;
        [
            (1.0 + alpha * a) / a0,
            (-2.0 * cos) / a0,
            (1.0 - alpha * a) / a0,
            (-2.0 * cos) / a0,
            (1.0 - alpha / a) / a0,
        ]
    }

    /// Gain of the band at `freq_hz`, in dB.
    pub fn response_db(&self, freq_hz: f64, sample_rate: u32) -> f64 {
        biquad_response_db(&self.coefficients(sample_rate), freq_hz, sample_rate)
    }
}

/// A shelf's slope: as steep as it gets without a bump on either side.
const SHELF_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Low shelf (RBJ Audio EQ Cookbook): `gain_db` at the bottom, half of it at
/// `freq_hz`, nothing at the top.
pub fn low_shelf(freq_hz: f32, gain_db: f32, sample_rate: u32) -> [f64; 5] {
    shelf(freq_hz, gain_db, sample_rate, 1.0)
}

/// High shelf (RBJ Audio EQ Cookbook): nothing at the bottom, half of
/// `gain_db` at `freq_hz`, all of it at the top.
pub fn high_shelf(freq_hz: f32, gain_db: f32, sample_rate: u32) -> [f64; 5] {
    shelf(freq_hz, gain_db, sample_rate, -1.0)
}

/// The cookbook's two shelves are each other's mirror: `side` is 1 for the low
/// one and -1 for the high one.
fn shelf(freq_hz: f32, gain_db: f32, sample_rate: u32, side: f64) -> [f64; 5] {
    let a = 10f64.powf(gain_db as f64 / 40.0);
    let w0 = std::f64::consts::TAU * freq_hz as f64 / sample_rate as f64;
    let cos = side * w0.cos();
    let slope = 2.0 * a.sqrt() * w0.sin() / (2.0 * SHELF_Q);
    let (more, less) = (a + 1.0, a - 1.0);
    let a0 = more + less * cos + slope;
    [
        a * (more - less * cos + slope) / a0,
        side * 2.0 * a * (less - more * cos) / a0,
        a * (more - less * cos - slope) / a0,
        side * -2.0 * (less + more * cos) / a0,
        (more + less * cos - slope) / a0,
    ]
}

/// Gain of a biquad `[b0, b1, b2, a1, a2]` at `freq_hz`, in dB.
pub fn biquad_response_db(c: &[f64; 5], freq_hz: f64, sample_rate: u32) -> f64 {
    let w = 2.0 * std::f64::consts::PI * freq_hz / sample_rate as f64;
    let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
    let num_re = c[0] + c[1] * c1 + c[2] * c2;
    let num_im = -(c[1] * s1 + c[2] * s2);
    let den_re = 1.0 + c[3] * c1 + c[4] * c2;
    let den_im = -(c[3] * s1 + c[4] * s2);
    10.0 * ((num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im)).log10()
}

/// A biquad with state (transposed direct form II, f64).
#[derive(Clone, Debug)]
pub struct Biquad {
    c: [f64; 5],
    z1: f64,
    z2: f64,
}

impl Biquad {
    pub fn new(coefficients: [f64; 5]) -> Self {
        Self {
            c: coefficients,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn peq(band: &PeqBand, sample_rate: u32) -> Self {
        Self::new(band.coefficients(sample_rate))
    }

    /// 2nd-order Butterworth low-pass, 3 dB down at `freq_hz`.
    pub fn butterworth_low_pass(freq_hz: f32, sample_rate: u32) -> Self {
        let (cos, a0, a1, a2) = butterworth(freq_hz, sample_rate);
        let b = (1.0 - cos) / a0;
        Self::new([0.5 * b, b, 0.5 * b, a1, a2])
    }

    /// 2nd-order Butterworth high-pass, 3 dB down at `freq_hz`.
    pub fn butterworth_high_pass(freq_hz: f32, sample_rate: u32) -> Self {
        let (cos, a0, a1, a2) = butterworth(freq_hz, sample_rate);
        let b = (1.0 + cos) / a0;
        Self::new([0.5 * b, -b, 0.5 * b, a1, a2])
    }

    /// Change the filter while it runs. Small steps don't click.
    pub fn set_coefficients(&mut self, coefficients: [f64; 5]) {
        self.c = coefficients;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = self.c[0] * x + self.z1;
        self.z1 = self.c[1] * x - self.c[3] * y + self.z2;
        self.z2 = self.c[2] * x - self.c[4] * y;
        y as f32
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// What rings on in the filter is below `level`.
    pub fn is_below(&self, level: f64) -> bool {
        self.z1.abs() < level && self.z2.abs() < level
    }

    /// Drop state far below hearing. A low filter rings on for seconds after
    /// the sound stops, down to numbers so small that the CPU is slow with
    /// them; called once a block, this keeps it from getting there.
    pub fn flush_tiny(&mut self) {
        if self.is_below(1e-30) {
            self.reset();
        }
    }
}

/// What the Butterworth low- and high-pass share (RBJ Audio EQ Cookbook,
/// Q = 1/√2): cos w0, a0, and the normalised a1 and a2.
fn butterworth(freq_hz: f32, sample_rate: u32) -> (f64, f64, f64, f64) {
    let w0 = std::f64::consts::TAU * freq_hz as f64 / sample_rate as f64;
    let alpha = w0.sin() * std::f64::consts::FRAC_1_SQRT_2;
    let a0 = 1.0 + alpha;
    (w0.cos(), a0, -2.0 * w0.cos() / a0, (1.0 - alpha) / a0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_peq_response_matches_filter() {
        let band = PeqBand {
            freq_hz: 1000.0,
            gain_db: -6.0,
            q: 2.0,
        };
        assert!((band.response_db(1000.0, 48_000) + 6.0).abs() < 1e-6);
        assert!(band.response_db(50.0, 48_000).abs() < 0.05);
        assert!(band.response_db(15_000.0, 48_000).abs() < 0.1);

        // A 1 kHz sine through the filter comes out 6 dB down.
        let mut f = Biquad::peq(&band, 48_000);
        let (mut sum_in, mut sum_out) = (0.0f64, 0.0f64);
        for i in 0..48_000 {
            let x = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin();
            let y = f.process(x);
            if i >= 4800 {
                sum_in += (x * x) as f64;
                sum_out += (y * y) as f64;
            }
        }
        let gain = 10.0 * (sum_out / sum_in).log10();
        assert!((gain + 6.0).abs() < 0.05, "gain {gain}");
    }

    #[test]
    fn test_shelves_lift_their_side_only() {
        for gain in [-12.0f32, 6.0] {
            let low = low_shelf(150.0, gain, 48_000);
            let high = high_shelf(5_000.0, gain, 48_000);
            let at = |c: &[f64; 5], hz| biquad_response_db(c, hz, 48_000);
            let gain = f64::from(gain);
            assert!((at(&low, 10.0) - gain).abs() < 0.05);
            assert!((at(&low, 150.0) - gain / 2.0).abs() < 1e-6);
            assert!(at(&low, 5_000.0).abs() < 0.05);
            assert!((at(&high, 22_000.0) - gain).abs() < 0.05);
            assert!((at(&high, 5_000.0) - gain / 2.0).abs() < 1e-6);
            assert!(at(&high, 200.0).abs() < 0.05);
        }
        for c in [
            low_shelf(150.0, 0.0, 48_000),
            high_shelf(5_000.0, 0.0, 48_000),
        ] {
            assert_eq!(
                [c[0], c[1], c[2]],
                [1.0, c[3], c[4]],
                "0 dB changes nothing"
            );
        }
    }
}
