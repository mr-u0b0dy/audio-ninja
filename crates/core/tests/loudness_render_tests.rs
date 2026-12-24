// SPDX-License-Identifier: Apache-2.0

use audio_ninja::loudness::{GatedLoudness, KWeighting, LoudnessNormalizer, LoudnessTarget};
use audio_ninja::render::{ReferenceRenderer, RenderOptions, Renderer};
use audio_ninja::AudioBlock;

fn peak_linear(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max)
}

fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn sine(hz: f32, amp: f32, frames: usize, sr: u32) -> Vec<f32> {
    (0..frames)
        .map(|i| amp * (2.0 * std::f32::consts::PI * hz * i as f32 / sr as f32).sin())
        .collect()
}

/// Stream `channels` through `f` in 1024-frame blocks.
fn blocks(channels: &[Vec<f32>], sr: u32, mut f: impl FnMut(AudioBlock)) {
    let n = channels[0].len();
    let mut at = 0;
    while at < n {
        let end = (at + 1024).min(n);
        f(AudioBlock {
            sample_rate: sr,
            channels: channels.iter().map(|c| c[at..end].to_vec()).collect(),
        });
        at = end;
    }
}

fn integrated(channels: &[Vec<f32>], sr: u32) -> f64 {
    let mut m = GatedLoudness::new(sr);
    blocks(channels, sr, |b| m.add(&b));
    m.integrated().expect("above the gate")
}

#[test]
fn test_k_weighting_matches_bs1770_at_48k() {
    let c = KWeighting::new(48_000).coefficients();
    let want = [
        [
            1.53512485958697,
            -2.69169618940638,
            1.19839281085285,
            -1.69065929318241,
            0.73248077421585,
        ],
        [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621],
    ];
    for (got, want) in c.iter().zip(&want) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-6, "{got:?} vs {want:?}");
        }
    }
}

#[test]
fn test_full_scale_sine_in_one_channel_reads_minus_3_lufs() {
    // BS.1770's calibration: a 0 dBFS 997 Hz sine in one front channel.
    let sr = 48_000;
    let n = sr as usize * 5;
    let l = integrated(&[sine(997.0, 1.0, n, sr), vec![0.0; n]], sr);
    assert!((l - (-3.01)).abs() < 0.05, "{l:.3} LUFS");
    // At 44.1 kHz too (the filter is designed per rate).
    let sr = 44_100;
    let n = sr as usize * 5;
    let l = integrated(&[sine(997.0, 1.0, n, sr), vec![0.0; n]], sr);
    assert!((l - (-3.01)).abs() < 0.05, "{l:.3} LUFS at 44.1 kHz");
}

#[test]
fn test_silence_is_gated_out() {
    let sr = 48_000;
    let n = sr as usize * 6;
    let tone = sine(1000.0, 0.1, n, sr);
    let alone = integrated(std::slice::from_ref(&tone), sr);
    let mut with_silence = tone;
    with_silence.extend(vec![0.0; n]);
    let gated = integrated(&[with_silence], sr);
    // Only the few 400 ms blocks across the edge (partly tone) count.
    assert!((alone - gated).abs() < 0.2, "{alone:.2} vs {gated:.2}");
    let mut silence_only = vec![0.0; n];
    silence_only.extend(sine(1000.0, 0.1, n, sr));
    assert!((integrated(&[silence_only], sr) - alone).abs() < 0.2);
}

#[test]
fn test_renderer_normalizes_to_streaming_target() {
    let sr = 48_000;
    let mut renderer = ReferenceRenderer::new(sr);
    renderer.set_loudness_target(LoudnessTarget::StreamingMusic);
    let opts = RenderOptions::default();
    let n = sr as usize * 15;
    // About −24 LUFS in, stereo: 10 dB of boost needed.
    let input = vec![sine(1000.0, 0.063, n, sr), sine(1000.0, 0.063, n, sr)];
    let mut out = [Vec::new(), Vec::new()];
    blocks(&input, sr, |b| {
        let r = renderer.render(b, &opts);
        out[0].extend(&r.channels[0]);
        out[1].extend(&r.channels[1]);
    });
    let tail: Vec<Vec<f32>> = out.iter().map(|c| c[sr as usize * 10..].to_vec()).collect();
    let l = integrated(&tail, sr);
    assert!(
        (l - (-14.0)).abs() < 0.3,
        "settled at {l:.2} LUFS, target -14"
    );
}

#[test]
fn test_normalizer_settles_instead_of_pumping() {
    // Loud and quiet passages (20 dB apart) alternating every 2 s.
    let sr = 48_000;
    let section = sr as usize * 2;
    let mut signal = Vec::new();
    for k in 0..15 {
        let amp = if k % 2 == 0 { 0.3 } else { 0.03 };
        signal.extend(sine(440.0, amp, section, sr));
    }
    let mut norm = LoudnessNormalizer::new(sr, LoudnessTarget::Television);
    let mut gains = Vec::new();
    let mut out = Vec::new();
    blocks(&[signal], sr, |mut b| {
        norm.normalize(&mut b);
        gains.push(norm.gain_db());
        out.extend(b.channels.swap_remove(0));
    });
    // After the first 10 s the gain barely moves.
    let late = &gains[gains.len() * 2 / 3..];
    let (lo, hi) = late
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), &g| (lo.min(g), hi.max(g)));
    assert!(hi - lo < 1.0, "gain swings {lo:.2}..{hi:.2} dB");
    // The quiet passages stay 20 dB below the loud ones.
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let loud = rms(&out[section * 12 + 4800..section * 13 - 4800]);
    let quiet = rms(&out[section * 13 + 4800..section * 14 - 4800]);
    let ratio = 20.0 * (loud / quiet).log10();
    assert!((ratio - 20.0).abs() < 1.0, "loud/quiet {ratio:.2} dB");
}

#[test]
fn test_boost_is_limited() {
    // −40 LUFS would need +26 dB to reach −14: the boost stops at 12 dB.
    let sr = 48_000;
    let mut norm = LoudnessNormalizer::new(sr, LoudnessTarget::StreamingMusic);
    blocks(&[sine(1000.0, 0.01, sr as usize * 20, sr)], sr, |mut b| {
        norm.normalize(&mut b)
    });
    assert!((norm.gain_db() - 12.0).abs() < 0.05, "{}", norm.gain_db());
}

#[test]
fn test_silence_does_not_raise_the_gain() {
    let sr = 48_000;
    let mut norm = LoudnessNormalizer::new(sr, LoudnessTarget::StreamingMusic);
    blocks(&[vec![0.0; sr as usize * 5]], sr, |mut b| {
        norm.normalize(&mut b)
    });
    assert_eq!(norm.gain_db(), 0.0);
    blocks(&[vec![1e-5; sr as usize * 5]], sr, |mut b| {
        norm.normalize(&mut b)
    });
    assert_eq!(norm.gain_db(), 0.0, "below the absolute gate");
}

#[test]
fn test_renderer_headroom_limits_peaks() {
    let sr = 48000;
    let mut renderer = ReferenceRenderer::new(sr);
    renderer.set_headroom_db(3.0);

    // Block with peaks close to full scale
    let frames = 1000;
    let block = AudioBlock {
        sample_rate: sr,
        channels: vec![vec![0.99; frames], vec![0.99; frames]],
    };

    let before_peak = peak_linear(&block.channels[0]);

    let opts = RenderOptions::default();
    let output = renderer.render(block, &opts);

    let after_peak = peak_linear(&output.channels[0]);
    let threshold = db_to_linear(-3.0);

    assert!(
        after_peak <= threshold * 1.01,
        "peak {} exceeds -3dB threshold {}",
        after_peak,
        threshold
    );
    assert!(
        after_peak <= before_peak,
        "peak should not increase after limiting"
    );
}
