// SPDX-License-Identifier: Apache-2.0

//! Sample-rate conversion against analytic signals: tones come out where
//! they should, with error and aliasing far below audibility.

use audio_ninja::resample::Resampler;
use audio_ninja::AudioBlock;
use std::f64::consts::PI;

fn tone(rate: u32, hz: f64, frames: usize, amp: f64) -> Vec<f32> {
    (0..frames)
        .map(|i| (amp * (2.0 * PI * hz * i as f64 / rate as f64).sin()) as f32)
        .collect()
}

fn convert(from: u32, to: u32, input: &[Vec<f32>], chunk: usize) -> Vec<Vec<f32>> {
    let mut r = Resampler::new(from, to, input.len());
    let mut out = vec![Vec::new(); input.len()];
    let frames = input[0].len();
    let mut at = 0;
    while at < frames {
        let n = chunk.min(frames - at);
        let block = AudioBlock {
            sample_rate: from,
            channels: input.iter().map(|c| c[at..at + n].to_vec()).collect(),
        };
        for (o, c) in out.iter_mut().zip(r.process(&block).channels) {
            o.extend(c);
        }
        at += n;
    }
    for (o, c) in out.iter_mut().zip(r.flush().channels) {
        o.extend(c);
    }
    out
}

/// Error of `got` against `want`, in dB relative to `want`'s RMS, away from
/// the ends (where the input is taken to start and stop abruptly).
fn error_db(got: &[f32], want: &[f32], edge: usize) -> f64 {
    let range = edge..got.len().min(want.len()) - edge;
    let (mut e, mut s) = (0.0f64, 0.0f64);
    for i in range {
        e += (got[i] as f64 - want[i] as f64).powi(2);
        s += (want[i] as f64).powi(2);
    }
    10.0 * (e / s).log10()
}

fn rms_db(x: &[f32], edge: usize) -> f64 {
    let x = &x[edge..x.len() - edge];
    let p = x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * p.log10()
}

#[test]
fn test_tones_convert_accurately_between_common_rates() {
    for (from, to) in [
        (44_100, 48_000),
        (48_000, 44_100),
        (44_100, 96_000),
        (96_000, 48_000),
        (48_000, 96_000),
        (22_050, 48_000),
    ] {
        for hz in [100.0, 1_000.0, 9_000.0] {
            let input = tone(from, hz, from as usize / 2, 0.5);
            let got = &convert(from, to, &[input], 4096)[0];
            let want = tone(to, hz, got.len(), 0.5);
            let err = error_db(got, &want, to as usize / 100);
            println!("{from} → {to}, {hz} Hz: error {err:.1} dB");
            assert!(err < -80.0, "{from} → {to}, {hz} Hz: error {err:.1} dB");
        }
    }
}

#[test]
fn test_output_length_and_unity_dc() {
    let input = vec![vec![0.25f32; 44_100]; 2];
    let out = convert(44_100, 48_000, &input, 1000);
    assert_eq!(out[0].len(), 48_000);
    assert_eq!(out[1].len(), 48_000);
    for &v in &out[0][500..47_500] {
        assert!((v - 0.25).abs() < 1e-4, "{v}");
    }
}

#[test]
fn test_downsampling_removes_content_above_the_new_nyquist() {
    // 30 kHz is above 24 kHz: it must not alias down to 18 kHz.
    let input = tone(96_000, 30_000.0, 48_000, 0.5);
    let out = &convert(96_000, 48_000, &[input], 4096)[0];
    let level = rms_db(out, 480);
    println!("30 kHz after 96 → 48 kHz: {level:.1} dB (input -9 dB)");
    assert!(level < -9.0 - 80.0, "alias at {level:.1} dB");
}

#[test]
fn test_block_size_does_not_change_the_output() {
    let input = vec![
        tone(44_100, 440.0, 10_000, 0.7),
        tone(44_100, 3_000.0, 10_000, 0.3),
    ];
    let whole = convert(44_100, 48_000, &input, 10_000);
    for chunk in [1, 7, 64, 1023] {
        assert_eq!(
            convert(44_100, 48_000, &input, chunk),
            whole,
            "chunk {chunk}"
        );
    }
}

#[test]
fn test_reset_starts_over() {
    let input = tone(48_000, 1_000.0, 4_800, 0.5);
    let block = AudioBlock {
        sample_rate: 48_000,
        channels: vec![input],
    };
    let mut r = Resampler::new(48_000, 44_100, 1);
    let first = r.process(&block);
    r.process(&block);
    r.reset();
    assert_eq!(r.process(&block).channels, first.channels);
}
