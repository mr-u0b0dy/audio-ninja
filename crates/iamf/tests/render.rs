// SPDX-License-Identifier: Apache-2.0

//! libiamf's renderer through the wrapper: an object at a loudspeaker's
//! place comes out of that loudspeaker's channel.

#[path = "common/iamf_writer.rs"]
mod iamf_writer;

use audio_ninja_iamf::{decode_all, Configure, Decoder, DecoderConfig, Sample, SoundSystem};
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

/// Decoders are independent: one that is set up, used and closed while
/// another plays leaves the other alone. (libiamf 2.0.1 as published shares
/// its downmix factors between them; see `crates/iamf-sys/patches`.)
#[test]
fn a_second_decoder_does_not_change_the_first() {
    let bed = |dmixp_mode| {
        w::write(
            &[w::Element {
                id: 1,
                kind: w::Kind::Mixable {
                    layout: w::L7_1_4,
                    coupled: 5,
                    dmixp_mode,
                },
                channels: vec![w::sine(500.0, 9_600); 12],
            }],
            &[w::Mix {
                id: 1,
                label: None,
                elements: vec![1],
                loudness: vec![w::Measured::Speakers(0, -20.0)],
            }],
        )
    };
    let config = DecoderConfig {
        layout: SoundSystem::Surround3_1_2,
        peak_limiter_db: None,
        ..DecoderConfig::default()
    };
    let (first, second) = (bed(1), bed(2));
    let alone = decode_all::<i32>(&first, &config).unwrap().samples;
    assert_ne!(alone, decode_all::<i32>(&second, &config).unwrap().samples);

    let mut decoder = Decoder::<i32>::new(&config).unwrap();
    let Configure::Ready { consumed } = decoder.configure(&first).unwrap() else {
        panic!("descriptors are complete");
    };
    decode_all::<i32>(&second, &config).unwrap();
    let mut pcm = vec![0; decoder.frame_buffer_len().unwrap()];
    let mut rest = &first[consumed..];
    let mut got = Vec::new();
    while !rest.is_empty() {
        let d = decoder.decode(rest, &mut pcm).unwrap();
        got.extend_from_slice(&pcm[..d.frames * decoder.channels()]);
        rest = &rest[d.consumed..];
    }
    let frames = decoder.flush(&mut pcm).unwrap();
    got.extend_from_slice(&pcm[..frames * decoder.channels()]);
    assert!(got == alone, "the second decoder changed the first");
}
