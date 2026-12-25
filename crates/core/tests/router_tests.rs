// SPDX-License-Identifier: Apache-2.0

use audio_ninja::router::{validate_routes, ChannelRouter, Route, RouteError, SinkSlot};
use audio_ninja::AudioBlock;

const SR: u32 = 48_000;

fn speakers(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

fn slot(id: &str, channels: usize) -> SinkSlot {
    SinkSlot {
        id: id.into(),
        channels,
        discrete: true,
    }
}

fn route(speaker: &str, sink: &str, channel: usize) -> Route {
    Route {
        speaker_id: speaker.into(),
        sink_id: sink.into(),
        channel,
        trim_db: 0.0,
        delay_ms: 0.0,
        peq: Vec::new(),
    }
}

/// A bed where speaker `i` carries the constant value `i + 1`.
fn marked_bed(n: usize, frames: usize) -> AudioBlock {
    AudioBlock {
        sample_rate: SR,
        channels: (0..n).map(|i| vec![(i + 1) as f32 * 0.1; frames]).collect(),
    }
}

#[test]
fn test_routes_speakers_to_configured_channels() {
    let spk = speakers(&["FL", "FR", "C", "LFE", "SL", "SR"]);
    // Wire in reverse order onto an 8-channel sink.
    let routes: Vec<Route> = spk
        .iter()
        .enumerate()
        .map(|(i, s)| route(s, "null:8", 5 - i))
        .collect();
    let mut router = ChannelRouter::new(&routes, &spk, &[slot("null:8", 8)], SR).unwrap();

    let mut out = Vec::new();
    router.process(&marked_bed(6, 64), &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].channels.len(), 8);
    for i in 0..6 {
        let expect = (i + 1) as f32 * 0.1;
        assert!(out[0].channels[5 - i].iter().all(|&x| x == expect));
    }
    assert!(out[0].channels[6].iter().all(|&x| x == 0.0));
    assert!(out[0].channels[7].iter().all(|&x| x == 0.0));
}

#[test]
fn test_trim_scales_amplitude() {
    let spk = speakers(&["FL"]);
    let mut r = route("FL", "null", 0);
    r.trim_db = -6.0206;
    let mut router = ChannelRouter::new(&[r], &spk, &[slot("null", 2)], SR).unwrap();
    let bed = AudioBlock {
        sample_rate: SR,
        channels: vec![vec![0.8; 32]],
    };
    let mut out = Vec::new();
    router.process(&bed, &mut out);
    assert!((out[0].channels[0][0] - 0.4).abs() < 1e-3);
    let level = router.speaker_levels()[0];
    assert!((level.peak_db - -7.96).abs() < 0.05, "{}", level.peak_db);
}

#[test]
fn test_delay_shifts_across_blocks() {
    let spk = speakers(&["FL"]);
    let mut r = route("FL", "null", 1);
    r.delay_ms = 10.0; // 480 samples at 48 kHz
    let mut router = ChannelRouter::new(&[r], &spk, &[slot("null", 2)], SR).unwrap();

    // An impulse at sample 100 of the first 256-frame block.
    let mut first = vec![0.0f32; 256];
    first[100] = 1.0;
    let mut out = Vec::new();
    let mut heard = Vec::new();
    for block in 0..4 {
        let samples = if block == 0 {
            first.clone()
        } else {
            vec![0.0; 256]
        };
        let bed = AudioBlock {
            sample_rate: SR,
            channels: vec![samples],
        };
        router.process(&bed, &mut out);
        heard.extend_from_slice(&out[0].channels[1]);
        assert!(out[0].channels[0].iter().all(|&x| x == 0.0));
    }
    let at = heard.iter().position(|&x| x == 1.0).expect("impulse");
    assert_eq!(at, 580);
}

#[test]
fn test_shared_channel_sums_and_unrouted_is_silent() {
    let spk = speakers(&["L", "R", "C"]);
    let routes = vec![route("L", "null", 0), route("C", "null", 0)];
    let mut router = ChannelRouter::new(&routes, &spk, &[slot("null", 2)], SR).unwrap();
    let mut out = Vec::new();
    router.process(&marked_bed(3, 16), &mut out);
    assert!((out[0].channels[0][0] - 0.4).abs() < 1e-6); // 0.1 + 0.3
    assert!(out[0].channels[1].iter().all(|&x| x == 0.0)); // R unrouted
    assert_eq!(router.speaker_levels()[1].peak_db, -120.0);
}

#[test]
fn test_routes_to_several_sinks() {
    let spk = speakers(&["L", "R"]);
    let routes = vec![route("L", "a", 0), route("R", "b", 1)];
    let mut router = ChannelRouter::new(&routes, &spk, &[slot("a", 2), slot("b", 2)], SR).unwrap();
    let mut out = Vec::new();
    router.process(&marked_bed(2, 8), &mut out);
    assert_eq!(out.len(), 2);
    assert!((out[0].channels[0][0] - 0.1).abs() < 1e-6);
    assert!((out[1].channels[1][0] - 0.2).abs() < 1e-6);
    assert_eq!(out[1].channels[0][0], 0.0);
}

#[test]
fn test_validation_errors() {
    let spk = speakers(&["L", "R"]);
    let sinks = [
        slot("null", 2),
        SinkSlot {
            id: "zone".into(),
            channels: 2,
            discrete: false,
        },
    ];
    let check = |routes: Vec<Route>| validate_routes(&routes, &spk, &sinks);

    assert!(check(vec![route("L", "null", 0), route("R", "null", 1)]).is_ok());
    assert!(matches!(
        check(vec![route("X", "null", 0)]),
        Err(RouteError::UnknownSpeaker(_))
    ));
    assert!(matches!(
        check(vec![route("L", "nope", 0)]),
        Err(RouteError::UnknownSink(_))
    ));
    assert!(matches!(
        check(vec![route("L", "null", 2)]),
        Err(RouteError::ChannelOutOfRange { channel: 2, .. })
    ));
    assert!(matches!(
        check(vec![route("L", "zone", 0)]),
        Err(RouteError::NotDiscrete(_))
    ));
    assert!(matches!(
        check(vec![route("L", "null", 0), route("L", "null", 1)]),
        Err(RouteError::Duplicate(_))
    ));
    let mut loud = route("L", "null", 0);
    loud.trim_db = 20.0;
    assert!(matches!(check(vec![loud]), Err(RouteError::OutOfRange(_))));
    let mut late = route("L", "null", 0);
    late.delay_ms = 501.0;
    assert!(matches!(check(vec![late]), Err(RouteError::OutOfRange(_))));
    let mut nan = route("L", "null", 0);
    nan.trim_db = f32::NAN;
    assert!(matches!(check(vec![nan]), Err(RouteError::OutOfRange(_))));
}

#[test]
fn test_route_json_defaults() {
    let r: Route =
        serde_json::from_str(r#"{"speaker_id":"SL","sink_id":"null:8","channel":4}"#).unwrap();
    assert_eq!(r.trim_db, 0.0);
    assert_eq!(r.delay_ms, 0.0);
}

fn sine_gain_db(router: &mut ChannelRouter, freq: f32) -> f64 {
    router.reset();
    let frames = 1024;
    let (mut sum_in, mut sum_out) = (0.0f64, 0.0f64);
    let mut out = Vec::new();
    for block in 0..48 {
        let input: Vec<f32> = (0..frames)
            .map(|i| {
                let n = (block * frames + i) as f32;
                (2.0 * std::f32::consts::PI * freq * n / SR as f32).sin() * 0.5
            })
            .collect();
        let bed = AudioBlock {
            sample_rate: SR,
            channels: vec![input.clone()],
        };
        router.process(&bed, &mut out);
        if block >= 8 {
            sum_in += input.iter().map(|&x| (x * x) as f64).sum::<f64>();
            sum_out += out[0].channels[0]
                .iter()
                .map(|&x| (x * x) as f64)
                .sum::<f64>();
        }
    }
    10.0 * (sum_out / sum_in).log10()
}

#[test]
fn test_peq_cuts_its_band_only() {
    use audio_ninja::dsp::PeqBand;
    let spk = speakers(&["FL"]);
    let mut r = route("FL", "null", 0);
    r.peq = vec![PeqBand {
        freq_hz: 1000.0,
        gain_db: -6.0,
        q: 4.0,
    }];
    let mut router = ChannelRouter::new(&[r], &spk, &[slot("null", 2)], SR).unwrap();
    let at_band = sine_gain_db(&mut router, 1000.0);
    let below = sine_gain_db(&mut router, 100.0);
    assert!((at_band + 6.0).abs() < 0.1, "1 kHz: {at_band} dB");
    assert!(below.abs() < 0.1, "100 Hz: {below} dB");
}

#[test]
fn test_peq_bands_are_validated() {
    use audio_ninja::dsp::PeqBand;
    let spk = speakers(&["FL"]);
    let band = |freq_hz, gain_db, q| PeqBand {
        freq_hz,
        gain_db,
        q,
    };
    for bad in [
        band(10.0, -3.0, 1.0),
        band(1000.0, 20.0, 1.0),
        band(1000.0, -3.0, 0.0),
        band(f32::NAN, -3.0, 1.0),
    ] {
        let mut r = route("FL", "null", 0);
        r.peq = vec![bad];
        assert!(
            matches!(
                validate_routes(&[r], &spk, &[slot("null", 2)]),
                Err(RouteError::OutOfRange(_))
            ),
            "{bad:?}"
        );
    }
    let mut r = route("FL", "null", 0);
    r.peq = vec![band(100.0, -3.0, 1.0); 11];
    assert!(validate_routes(&[r], &spk, &[slot("null", 2)]).is_err());
}

#[test]
fn test_route_json_without_peq_still_loads() {
    let r: Route = serde_json::from_str(
        r#"{"speaker_id":"FL","sink_id":"null","channel":0,"trim_db":-1.0,"delay_ms":2.0}"#,
    )
    .unwrap();
    assert!(r.peq.is_empty());
    // An empty EQ is not written out.
    assert!(!serde_json::to_string(&r).unwrap().contains("peq"));
}

#[test]
fn test_bypass_ignores_trim_delay_and_eq() {
    use audio_ninja::dsp::PeqBand;
    let spk = speakers(&["FL"]);
    let mut r = route("FL", "null", 0);
    r.trim_db = -12.0;
    r.delay_ms = 10.0;
    r.peq = vec![PeqBand {
        freq_hz: 1000.0,
        gain_db: -6.0,
        q: 1.0,
    }];
    let mut router = ChannelRouter::new(&[r], &spk, &[slot("null", 2)], SR).unwrap();
    router.set_bypass(true);
    let input: Vec<f32> = (0..256).map(|i| (i as f32 * 0.1).sin()).collect();
    let bed = AudioBlock {
        sample_rate: SR,
        channels: vec![input.clone()],
    };
    let mut out = Vec::new();
    router.process(&bed, &mut out);
    assert_eq!(out[0].channels[0], input);
    router.set_bypass(false);
    router.process(&bed, &mut out);
    // 10 ms of delay: the first 256 samples are silent again.
    assert!(out[0].channels[0].iter().all(|&x| x == 0.0));
}

#[test]
fn test_zone_gains_by_speaker_id() {
    use audio_ninja::router::stereo_zone_gains;
    let h = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(stereo_zone_gains("FL"), (1.0, 0.0));
    assert_eq!(stereo_zone_gains("FR"), (0.0, 1.0));
    assert_eq!(stereo_zone_gains("C"), (h, h));
    assert_eq!(stereo_zone_gains("LFE"), (0.0, 0.0));
    assert_eq!(stereo_zone_gains("LFE2"), (0.0, 0.0));
    for left in ["SL", "RL", "TFL", "TRL", "TSL", "WL"] {
        assert_eq!(stereo_zone_gains(left), (h, 0.0), "{left}");
    }
    for right in ["SR", "RR", "TFR", "TRR", "TSR", "WR"] {
        assert_eq!(stereo_zone_gains(right), (0.0, h), "{right}");
    }
    assert_eq!(stereo_zone_gains("custom"), (h, h));
}

#[test]
fn test_zone_gains_from_layout_match_the_id_rule_for_presets() {
    use audio_ninja::router::{stereo_zone_gains, stereo_zone_gains_for};
    for name in audio_ninja::presets::preset_names() {
        for s in &audio_ninja::SpeakerLayout::from_preset(name)
            .unwrap()
            .speakers
        {
            // The id rule cannot know that screen-edge speakers are at the front.
            if s.id.starts_with("SC") {
                continue;
            }
            assert_eq!(
                stereo_zone_gains_for(s),
                stereo_zone_gains(&s.id),
                "{name} {}",
                s.id
            );
        }
    }
}

#[test]
fn test_zone_gains_for_custom_ids_follow_position() {
    use audio_ninja::router::stereo_zone_gains_for;
    use audio_ninja::{SpeakerDescriptor, SpeakerKind};
    let h = std::f32::consts::FRAC_1_SQRT_2;
    // Ids that say nothing about where the speaker is.
    let at = |az, el| SpeakerDescriptor::new("kitchen", az, el, 2.0);
    assert_eq!(stereo_zone_gains_for(&at(-30.0, 0.0)), (1.0, 0.0));
    assert_eq!(stereo_zone_gains_for(&at(28.0, 0.0)), (0.0, 1.0));
    assert_eq!(stereo_zone_gains_for(&at(2.0, 0.0)), (h, h));
    assert_eq!(stereo_zone_gains_for(&at(-179.0, 0.0)), (h, h));
    assert_eq!(stereo_zone_gains_for(&at(-100.0, 0.0)), (h, 0.0));
    assert_eq!(stereo_zone_gains_for(&at(30.0, 40.0)), (0.0, h));
    let mut sub = at(-30.0, 0.0);
    sub.kind = SpeakerKind::Subwoofer;
    assert_eq!(stereo_zone_gains_for(&sub), (0.0, 0.0));
    // A label wins over a rough position.
    let mut labelled = at(10.0, 0.0);
    labelled.label = Some("M-110".into());
    assert_eq!(stereo_zone_gains_for(&labelled), (0.0, h));
}

#[test]
fn test_zone_downmix_carries_the_whole_layout() {
    use audio_ninja::router::ZoneDownmix;
    // Every speaker of a 7.1.4 layout is heard in the zone (LFE aside).
    let layout = audio_ninja::SpeakerLayout::from_preset("7.1.4").unwrap();
    let ids: Vec<String> = layout.speakers.iter().map(|s| s.id.clone()).collect();
    let mix = ZoneDownmix::new(&ids);
    let mut out = AudioBlock::silence(0, 0, SR);
    for (i, id) in ids.iter().enumerate() {
        let mut bed = AudioBlock::silence(ids.len(), 64, SR);
        bed.channels[i].fill(0.5);
        mix.process(&bed, &mut out);
        assert_eq!(out.channels.len(), 2);
        let energy: f32 = out.channels.iter().map(|c| c[10] * c[10]).sum();
        if id == "LFE" {
            assert_eq!(energy, 0.0, "LFE is left out");
        } else {
            assert!(energy > 0.1, "{id} is missing from the zone");
        }
    }
    // Left and right stay apart; the centre is shared.
    let mut bed = AudioBlock::silence(ids.len(), 8, SR);
    let fl = ids.iter().position(|s| s == "FL").unwrap();
    let c = ids.iter().position(|s| s == "C").unwrap();
    bed.channels[fl].fill(1.0);
    bed.channels[c].fill(0.2);
    mix.process(&bed, &mut out);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    assert!((out.channels[0][0] - (1.0 + 0.2 * h)).abs() < 1e-6);
    assert!((out.channels[1][0] - 0.2 * h).abs() < 1e-6);
}
