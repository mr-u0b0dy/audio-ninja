// SPDX-License-Identifier: Apache-2.0

use audio_ninja::meter::{fit_channels, linear_to_dbfs, measure_block, DBFS_FLOOR};
use audio_ninja::AudioBlock;

fn sine_block(amp: f32, frames: usize, channels: usize) -> AudioBlock {
    let ch: Vec<f32> = (0..frames)
        .map(|i| amp * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin())
        .collect();
    AudioBlock {
        sample_rate: 48000,
        channels: vec![ch; channels],
    }
}

#[test]
fn test_minus_20_dbfs_sine_reads_minus_20_peak() {
    // 1 kHz at 48 kHz: 48 samples per cycle, so the true peak is sampled.
    let amp = 10f32.powf(-20.0 / 20.0);
    let levels = measure_block(&sine_block(amp, 4800, 2));
    assert_eq!(levels.len(), 2);
    for l in levels {
        assert!((l.peak_db - -20.0).abs() < 0.5, "peak {}", l.peak_db);
        assert!((l.rms_db - -23.01).abs() < 0.5, "rms {}", l.rms_db);
        assert!(!l.clipped);
    }
}

#[test]
fn test_silence_reads_floor() {
    let block = AudioBlock::silence(2, 1024, 48000);
    for l in measure_block(&block) {
        assert_eq!(l.peak_db, DBFS_FLOOR);
        assert_eq!(l.rms_db, DBFS_FLOOR);
        assert!(!l.clipped);
    }
}

#[test]
fn test_full_scale_sample_clips() {
    let mut block = AudioBlock::silence(1, 256, 48000);
    block.channels[0][10] = 1.0;
    let levels = measure_block(&block);
    assert!(levels[0].clipped);
    assert!(levels[0].peak_db.abs() < 1e-4);
}

#[test]
fn test_linear_to_dbfs() {
    assert_eq!(linear_to_dbfs(0.0), DBFS_FLOOR);
    assert_eq!(linear_to_dbfs(-1.0), DBFS_FLOOR);
    assert!((linear_to_dbfs(0.5) - -6.0206).abs() < 1e-3);
    assert_eq!(linear_to_dbfs(1e-9), DBFS_FLOOR);
}

#[test]
fn test_fit_six_to_two_folds_centre() {
    let mut block = AudioBlock::silence(6, 8, 48000);
    block.channels[2] = vec![1.0; 8]; // centre only
    block.channels[3] = vec![1.0; 8]; // LFE is dropped
    let out = fit_channels(&block, 2);
    assert_eq!(out.channels.len(), 2);
    for ch in &out.channels {
        for &s in ch {
            assert!((s - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        }
    }
}

#[test]
fn test_fit_two_to_six_zero_fills() {
    let block = sine_block(0.5, 64, 2);
    let out = fit_channels(&block, 6);
    assert_eq!(out.channels.len(), 6);
    assert_eq!(out.channels[0], block.channels[0]);
    assert_eq!(out.channels[1], block.channels[1]);
    for ch in &out.channels[2..] {
        assert!(ch.iter().all(|&s| s == 0.0));
        assert_eq!(ch.len(), 64);
    }
}

#[test]
fn test_fit_same_count_is_identity() {
    let block = sine_block(0.5, 64, 2);
    assert_eq!(fit_channels(&block, 2), block);
}

fn level(block: &AudioBlock, ch: usize) -> f32 {
    block.channels[ch][0]
}

#[test]
fn test_fit_mono_plays_on_both_fronts() {
    let mut block = AudioBlock::silence(1, 8, 48000);
    block.channels[0] = vec![0.5; 8];
    let out = fit_channels(&block, 2);
    assert_eq!((level(&out, 0), level(&out, 1)), (0.5, 0.5));
    let out = fit_channels(&block, 6);
    assert_eq!(
        (level(&out, 0), level(&out, 1), level(&out, 2)),
        (0.5, 0.5, 0.0)
    );
}

#[test]
fn test_fit_stereo_to_mono_averages() {
    let mut block = AudioBlock::silence(2, 8, 48000);
    block.channels[0] = vec![1.0; 8];
    let out = fit_channels(&block, 1);
    assert_eq!(out.channels.len(), 1);
    assert_eq!(level(&out, 0), 0.5);
}

#[test]
fn test_fit_seven_one_folds_every_surround() {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    for (ch, left, right) in [
        (2usize, h, h), // centre
        (3, 0.0, 0.0),  // LFE dropped
        (4, h, 0.0),    // back left
        (5, 0.0, h),    // back right
        (6, h, 0.0),    // side left
        (7, 0.0, h),    // side right
    ] {
        let mut block = AudioBlock::silence(8, 4, 48000);
        block.channels[ch] = vec![1.0; 4];
        let out = fit_channels(&block, 2);
        assert!((level(&out, 0) - left).abs() < 1e-6, "ch {ch} left");
        assert!((level(&out, 1) - right).abs() < 1e-6, "ch {ch} right");
    }
}

#[test]
fn test_fit_seven_one_to_five_one() {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let mut block = AudioBlock::silence(8, 4, 48000);
    for (c, v) in [(0, 0.1), (2, 0.3), (3, 0.4), (4, 1.0), (6, 1.0), (7, 0.5)] {
        block.channels[c] = vec![v; 4];
    }
    let out = fit_channels(&block, 6);
    assert_eq!(level(&out, 0), 0.1);
    assert_eq!(level(&out, 2), 0.3);
    assert_eq!(level(&out, 3), 0.4, "LFE kept");
    assert!(
        (level(&out, 4) - 2.0 * h).abs() < 1e-6,
        "back and side left"
    );
    assert!((level(&out, 5) - 0.5 * h).abs() < 1e-6);
}

#[test]
fn test_fit_quad_to_stereo() {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let mut block = AudioBlock::silence(4, 4, 48000);
    block.channels[3] = vec![1.0; 4]; // back right
    let out = fit_channels(&block, 2);
    assert_eq!(level(&out, 0), 0.0);
    assert!((level(&out, 1) - h).abs() < 1e-6);
}
