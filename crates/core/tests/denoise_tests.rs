// SPDX-License-Identifier: Apache-2.0

//! Noise reduction for live inputs, on a recorded voice with recorded and made
//! noises. Where the recordings are from: `NOTICE`.
#![cfg(feature = "denoise")]

use std::f32::consts::TAU;
use std::path::Path;

use audio_ninja::decode::FileDecoder;
use audio_ninja::denoise::{Cleaner, NoiseReduction};
use audio_ninja::live::{channel, LiveRead};
use audio_ninja::resample::Resampler;
use audio_ninja::AudioBlock;

const RATE: u32 = 48_000;
const BLOCK: usize = 1024;

fn fixture(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/noise")
        .join(name);
    let mut decoder = FileDecoder::open(&path).unwrap();
    let mut resampler = Resampler::new(decoder.info().sample_rate, RATE, 1);
    let mut out = Vec::new();
    while let Some(block) = decoder.read_block(BLOCK).unwrap() {
        out.extend_from_slice(&resampler.process(&block).channels[0]);
    }
    out.extend_from_slice(&resampler.flush().channels[0]);
    out
}

/// Hiss without its high notes, and a hum: about what a fan sounds like.
fn fan(frames: usize) -> Vec<f32> {
    let mut seed = 1u32;
    let mut low = 0.0f32;
    (0..frames)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let white = seed as f32 / u32::MAX as f32 - 0.5;
            low += 0.08 * (white - low);
            low + 0.02 * white + 0.02 * (i as f32 * TAU * 50.0 / RATE as f32).sin()
        })
        .collect()
}

fn power(x: &[f32]) -> f64 {
    x.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / x.len() as f64
}

fn db(ratio: f64) -> f64 {
    10.0 * ratio.log10()
}

/// `noise`, over and over, `snr` dB quieter than `voice`.
fn beside(voice: &[f32], noise: &[f32], snr: f64) -> Vec<f32> {
    let gain = (power(voice) / power(noise) / 10f64.powf(snr / 10.0)).sqrt() as f32;
    let noise = noise.iter().cycle();
    noise.take(voice.len()).map(|n| n * gain).collect()
}

fn sum(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| a + b).collect()
}

/// How far everything in `heard` that isn't `voice` is below it, in dB.
fn snr(voice: &[f32], heard: &[f32]) -> f64 {
    let pairs = || voice.iter().zip(heard).map(|(&v, &h)| (v as f64, h as f64));
    let gain = pairs().map(|(v, h)| v * h).sum::<f64>() / pairs().map(|(v, _)| v * v).sum::<f64>();
    let wanted = pairs().map(|(v, _)| (gain * v).powi(2)).sum::<f64>();
    let rest = pairs().map(|(v, h)| (h - gain * v).powi(2)).sum::<f64>();
    db(wanted / rest)
}

fn cleaner(level: NoiseReduction, channels: usize) -> Cleaner {
    Cleaner::new(level, RATE, channels).unwrap().unwrap()
}

/// What comes out for `input`, moved back by the delay.
fn clean(cleaner: &mut Cleaner, input: &[&[f32]]) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::new(); input.len()];
    let mut at = 0;
    while at < input[0].len() {
        let end = (at + BLOCK).min(input[0].len());
        let mut block = AudioBlock {
            sample_rate: cleaner.rate(),
            channels: input.iter().map(|c| c[at..end].to_vec()).collect(),
        };
        cleaner.process(&mut block);
        for (out, ch) in out.iter_mut().zip(block.channels) {
            assert_eq!(ch.len(), end - at);
            out.extend(ch);
        }
        at = end;
    }
    for ch in &mut out {
        ch.drain(..cleaner.delay());
    }
    out
}

#[test]
fn cleans_a_voice_from_noise() {
    let voice = fixture("speech.flac");
    let fan = fan(voice.len());
    let knocks = fixture("knocks.flac");
    // Level, noise, at least so much better.
    for (level, name, noise, better) in [
        (NoiseReduction::Light, "fan", &fan, 3.0),
        (NoiseReduction::Light, "knocks", &knocks, 5.0),
        (NoiseReduction::Strong, "fan", &fan, 6.0),
        (NoiseReduction::Strong, "knocks", &knocks, 3.0),
    ] {
        let noise = beside(&voice, noise, 0.0);
        let mix = sum(&voice, &noise);
        let heard = &clean(&mut cleaner(level, 1), &[&mix])[0];
        let (before, after) = (snr(&voice, &mix), snr(&voice, heard));
        println!("{level:?}, {name}: {before:.1} dB before, {after:.1} dB after");
        assert!(after > before + better, "{level:?}, {name}: {after:.1} dB");
    }
}

#[test]
fn takes_noise_alone_away() {
    let voice = fixture("speech.flac");
    let noise = beside(&voice, &fan(voice.len()), 5.0);
    for level in [NoiseReduction::Light, NoiseReduction::Strong] {
        let heard = &clean(&mut cleaner(level, 1), &[&noise])[0];
        // Both need a second to learn the noise.
        let second = RATE as usize;
        let less = db(power(&noise[second..]) / power(&heard[second..]).max(1e-12));
        println!("{level:?}: a fan alone is {less:.0} dB quieter");
        assert!(less > 20.0, "{level:?}: {less:.0} dB");
    }
}

#[test]
fn leaves_a_clean_voice_alone() {
    let voice = fixture("speech.flac");
    for (level, at_least) in [(NoiseReduction::Light, 9.0), (NoiseReduction::Strong, 25.0)] {
        let heard = &clean(&mut cleaner(level, 1), &[&voice])[0];
        let left = snr(&voice, heard);
        let louder = db(power(heard) / power(&voice));
        println!("{level:?}: {left:.1} dB, {louder:.1} dB louder");
        assert!(left > at_least, "{level:?}: {left:.1} dB");
        assert!(louder.abs() < 1.0, "{level:?}: {louder:.1} dB louder");
    }
}

#[test]
fn stays_within_its_delay_at_any_rate() {
    for (level, ms) in [
        (NoiseReduction::Light, 20.0),
        (NoiseReduction::Strong, 40.0),
    ] {
        let status = cleaner(level, 2).status();
        assert_eq!(status.level, level);
        assert!(status.added_ms <= ms, "{level:?}: {} ms", status.added_ms);
        for rate in [44_100, 96_000] {
            let mut c = Cleaner::new(level, rate, 1).unwrap().unwrap();
            assert!(c.status().added_ms < ms + 2.0, "{level:?} at {rate}");
            // Odd blocks come out as long as they went in.
            for frames in [1usize, 7, 441, 1024, 1023, 5000, 1, 480] {
                let mut block = AudioBlock::silence(1, frames, rate);
                c.process(&mut block);
                assert_eq!(block.frame_len(), frames);
            }
        }
    }
    assert!(Cleaner::new(NoiseReduction::Off, RATE, 2)
        .unwrap()
        .is_none());
}

#[test]
fn works_on_44100_too() {
    let voice = fixture("speech.flac");
    let mut to = Resampler::new(RATE, 44_100, 1);
    let mut there = |x: &[f32]| {
        to.reset();
        let block = AudioBlock {
            sample_rate: RATE,
            channels: vec![x.to_vec()],
        };
        let mut out = to.process(&block).channels.remove(0);
        out.extend(to.flush().channels.remove(0));
        out
    };
    let mix = there(&sum(&voice, &beside(&voice, &fan(voice.len()), 5.0)));
    let voice = there(&voice);
    let mut c = Cleaner::new(NoiseReduction::Strong, 44_100, 1)
        .unwrap()
        .unwrap();
    let heard = &clean(&mut c, &[&mix])[0];
    let after = snr(&voice, heard);
    assert!(after > 9.0, "{after:.1} dB");
}

#[test]
fn strong_keeps_the_stereo_picture() {
    let voice = fixture("speech.flac");
    let half: Vec<f32> = voice.iter().map(|x| x * 0.5).collect();
    let noise = beside(&voice, &fan(voice.len()), 10.0);
    let out = clean(
        &mut cleaner(NoiseReduction::Strong, 2),
        &[&sum(&voice, &noise), &half],
    );
    let quieter = db(power(&out[0]) / power(&out[1]));
    assert!((quieter - 6.0).abs() < 0.5, "{quieter:.1} dB apart");
}

/// Turning it on and off while an input plays: no step in the sound, and
/// nothing lost.
#[test]
fn changes_while_playing_without_a_click() {
    let hum = |i: usize| 0.2 * (i as f32 * TAU * 100.0 / RATE as f32).sin();
    let steepest = 0.2 * TAU * 100.0 / RATE as f32;
    let (mut writer, mut input) = channel("line", RATE, 1, 30);
    let mut heard = Vec::new();
    let mut written = 0;
    for step in 0..400 {
        let data: Vec<f32> = (written..written + 480).map(hum).collect();
        written += 480;
        writer.push(&data, 1, |x| x);
        match step {
            100 => input.set_cleaner(Some(Box::new(cleaner(NoiseReduction::Light, 1)))),
            300 => input.set_cleaner(None),
            _ => {}
        }
        if let LiveRead::Block(b) = input.read_block(480, 0) {
            heard.extend_from_slice(&b.channels[0]);
        }
        let on = input.stats().noise_reduction.map(|s| s.level);
        let expected = (100..300).contains(&step).then_some(NoiseReduction::Light);
        assert_eq!(on, expected, "step {step}");
    }
    let step = heard.windows(2).map(|w| (w[1] - w[0]).abs());
    let worst = step.fold(0.0, f32::max);
    assert!(worst < 4.0 * steepest, "a step of {worst}");
    let level = |from: usize| db(power(&heard[from..from + 4800]) / 0.02);
    assert!(level(20_000) > -1.0);
    assert!(level(heard.len() - 4800) > -1.0);
}

/// After a pause nothing from before it is heard.
#[test]
fn forgets_what_it_held_after_a_pause() {
    let (mut writer, mut input) = channel("mic", RATE, 1, 30);
    input.set_cleaner(Some(Box::new(cleaner(NoiseReduction::Light, 1))));
    let voice = fixture("speech.flac");
    for data in voice[..RATE as usize].chunks(480) {
        writer.push(data, 1, |x| x);
        let _ = input.read_block(480, 0);
    }
    input.reset();
    writer.flush();
    let mut heard = Vec::new();
    for _ in 0..20 {
        writer.push(&[0.0f32; 480], 1, |x| x);
        if let LiveRead::Block(b) = input.read_block(480, 0) {
            heard.extend_from_slice(&b.channels[0]);
        }
    }
    assert!(heard.len() > 8000);
    let loudest = heard.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(loudest < 1e-3, "{loudest}");
}
