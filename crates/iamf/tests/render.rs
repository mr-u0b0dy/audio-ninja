//! libiamf's renderer through the wrapper: an object at a loudspeaker's
//! place comes out of that loudspeaker's channel.

#[path = "common/iamf_writer.rs"]
mod iamf_writer;

use audio_ninja_iamf::{decode_all, DecoderConfig, Sample, SoundSystem};
use iamf_writer as w;

/// Gain of each output channel for one object.
fn gains(azimuth: i32, elevation: i32, layout: SoundSystem) -> Vec<f32> {
    let config = DecoderConfig {
        layout,
        peak_limiter_db: None,
        ..DecoderConfig::default()
    };
    let s = decode_all::<i32>(&w::object(azimuth, elevation, 4_800), &config).expect("decode");
    assert_eq!(s.frames(), 4_800);
    let sent = w::sine(500.0, 4_800);
    let energy: f32 = sent.iter().map(|x| x * x).sum();
    (0..s.channels)
        .map(|c| {
            let got = s.samples.iter().skip(c).step_by(s.channels);
            got.zip(&sent).map(|(g, x)| g.to_f32() * x).sum::<f32>() / energy
        })
        .collect()
}

#[test]
fn an_object_at_a_speaker_plays_from_it() {
    // (layout, [(azimuth to the left, elevation, channel)])
    type Case = (SoundSystem, &'static [(i32, i32, usize)]);
    let cases: [Case; 3] = [
        (SoundSystem::Stereo, &[(30, 0, 0), (-30, 0, 1)]),
        (
            SoundSystem::Surround5_1,
            &[(0, 0, 2), (30, 0, 0), (110, 0, 4), (-110, 0, 5)],
        ),
        (
            SoundSystem::Surround7_1_4,
            &[(90, 0, 4), (-135, 0, 7), (45, 35, 8), (-135, 35, 11)],
        ),
    ];
    for (layout, places) in cases {
        for &(az, el, channel) in places {
            let g = gains(az, el, layout);
            assert!(g[channel] > 0.98, "{layout:?} {az} {el}: {g:?}");
            let rest: f32 = g.iter().map(|g| g * g).sum::<f32>() - g[channel].powi(2);
            assert!(rest < 0.02, "{layout:?} {az} {el}: {g:?}");
        }
    }
}

#[test]
fn an_object_between_speakers_keeps_its_energy() {
    for layout in [
        SoundSystem::Stereo,
        SoundSystem::Surround5_1,
        SoundSystem::Surround7_1_4,
    ] {
        for (az, el) in [(10, 0), (70, 0), (180, 0), (60, 20)] {
            let e: f32 = gains(az, el, layout).iter().map(|g| g * g).sum();
            assert!((e - 1.0).abs() < 0.05, "{layout:?} {az} {el}: {e}");
        }
    }
}
