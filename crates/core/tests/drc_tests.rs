// SPDX-License-Identifier: Apache-2.0

use audio_ninja::loudness::DynamicRangeControl;
use audio_ninja::AudioBlock;

fn peak_linear(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max)
}

#[test]
fn test_drc_reduces_peaks_without_makeup_gain() {
    let sr = 48000;
    let frames = 2000;

    // Mono block with transient peaks over threshold
    let mut samples = vec![0.0f32; frames];
    // Create some peaks
    for i in (100..frames).step_by(200) {
        if i < frames {
            samples[i] = 0.9;
        }
        if i + 1 < frames {
            samples[i + 1] = 0.7;
        }
    }

    let block = AudioBlock {
        sample_rate: sr,
        channels: vec![samples.clone()],
    };
    // Once the attack (5 ms) is well over.
    let settled = 1000..;
    let before_peak = peak_linear(&block.channels[0][settled.clone()]);

    let mut drc = DynamicRangeControl::new(4.0, -20.0, 5.0, 80.0, sr);
    drc.set_makeup_gain(0.0); // focus on compression effect
    let mut processed = block.clone();
    drc.process(&mut processed);

    let after_peak = peak_linear(&processed.channels[0][settled]);
    assert!(
        after_peak < before_peak * 0.96,
        "peak not sufficiently reduced: before {} after {}",
        before_peak,
        after_peak
    );
}

#[test]
fn test_auto_makeup_restores_full_scale_and_lifts_quiet_audio() {
    let sr = 48_000;
    assert_eq!(DynamicRangeControl::auto_makeup_db(4.0, -20.0), 15.0);
    let makeup = DynamicRangeControl::auto_makeup_db(4.0, -20.0);
    let sine = |amp: f32| -> Vec<f32> {
        (0..sr as usize / 2)
            .map(|i| amp * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin())
            .collect()
    };

    // A full-scale tone stays at full scale, once the attack is over.
    let mut drc = DynamicRangeControl::new(4.0, -20.0, 5.0, 80.0, sr);
    drc.set_makeup_gain(makeup);
    let mut loud = AudioBlock {
        sample_rate: sr,
        channels: vec![sine(1.0)],
    };
    drc.process(&mut loud);
    let peak = peak_linear(&loud.channels[0][sr as usize / 10..]);
    assert!((0.95..=1.01).contains(&peak), "full scale: peak {peak}");

    // A tone below the threshold (−40 dBFS) is lifted by the make-up gain.
    let mut drc = DynamicRangeControl::new(4.0, -20.0, 5.0, 80.0, sr);
    drc.set_makeup_gain(makeup);
    let mut quiet = AudioBlock {
        sample_rate: sr,
        channels: vec![sine(0.01)],
    };
    drc.process(&mut quiet);
    let gain_db = 20.0 * (peak_linear(&quiet.channels[0]) / 0.01).log10();
    assert!(
        (gain_db - 15.0).abs() < 0.1,
        "quiet audio gained {gain_db} dB"
    );
}

#[test]
fn test_channels_share_one_gain() {
    // Left loud, right quiet: both get the left's gain, so the right's
    // level relative to the left is kept, and order does not matter.
    let sr = 48_000;
    let n = 4800;
    let left: Vec<f32> = (0..n)
        .map(|i| if i % 2 == 0 { 0.9 } else { -0.9 })
        .collect();
    let right: Vec<f32> = left.iter().map(|s| s * 0.1).collect();
    let mut drc = DynamicRangeControl::new(4.0, -20.0, 5.0, 80.0, sr);
    let mut block = AudioBlock {
        sample_rate: sr,
        channels: vec![left.clone(), right.clone()],
    };
    drc.process(&mut block);
    for i in 0..n {
        let ratio = block.channels[1][i] / block.channels[0][i];
        assert!((ratio - 0.1).abs() < 1e-5, "frame {i}: ratio {ratio}");
    }
    // Swapping the channels gives the same result, swapped.
    let mut drc = DynamicRangeControl::new(4.0, -20.0, 5.0, 80.0, sr);
    let mut swapped = AudioBlock {
        sample_rate: sr,
        channels: vec![right, left],
    };
    drc.process(&mut swapped);
    assert_eq!(swapped.channels[0], block.channels[1]);
    assert_eq!(swapped.channels[1], block.channels[0]);
}
