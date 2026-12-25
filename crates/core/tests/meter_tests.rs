// SPDX-License-Identifier: Apache-2.0

use audio_ninja::meter::{linear_to_dbfs, measure_block, DBFS_FLOOR};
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
