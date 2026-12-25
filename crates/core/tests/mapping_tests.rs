// SPDX-License-Identifier: Apache-2.0

use audio_ninja::mapping::*;
use audio_ninja::{SpeakerKind, SpeakerLayout, SpeakerRole};

#[test]
fn test_layout_from_name_stereo() {
    let layout = layout_from_name("stereo").expect("stereo layout should exist");
    assert_eq!(layout.name, "stereo");
    assert_eq!(layout.speakers.len(), 2);
    assert_eq!(layout.speakers[0].role(), SpeakerRole::FrontLeft);
    assert_eq!(layout.speakers[1].role(), SpeakerRole::FrontRight);
}

#[test]
fn test_presets_keep_their_v0_1_ids() {
    // Saved routes refer to these ids, so they must not change.
    let ids = |name: &str| layout_from_name(name).unwrap().ids().join(" ");
    assert_eq!(ids("stereo"), "FL FR");
    assert_eq!(ids("2.1"), "FL FR LFE");
    assert_eq!(ids("3.1"), "FL FR C LFE");
    assert_eq!(ids("quad"), "FL FR RL RR");
    assert_eq!(ids("5.1"), "FL FR C LFE SL SR");
    assert_eq!(ids("5.1.2"), "FL FR C LFE SL SR TFL TFR");
    assert_eq!(ids("7.1"), "FL FR C LFE SL SR RL RR");
    assert_eq!(ids("7.1.4"), "FL FR C LFE SL SR RL RR TFL TFR TRL TRR");
    assert_eq!(
        ids("9.1.6"),
        "FL FR C LFE SL SR RL RR TFL TFR TRL TRR WL WR TSL TSR"
    );
}

#[test]
fn test_presets_are_valid_v2_layouts() {
    for name in PRESET_NAMES {
        let layout = layout_from_name(name).unwrap();
        layout.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(layout.based_on.as_deref(), Some(*name));
        for s in &layout.speakers {
            assert!(s.label.is_some(), "{name} {} has no label", s.id);
            assert!(!s.name.is_empty());
            assert_eq!(s.is_subwoofer(), s.id == "LFE", "{name} {}", s.id);
        }
    }
}

#[test]
fn test_preset_labels_match_positions() {
    use audio_ninja::layout::Label;
    for name in PRESET_NAMES {
        for s in &layout_from_name(name).unwrap().speakers {
            let (az, _) = Label::parse(s.label.as_deref().unwrap()).unwrap().nominal();
            assert_eq!(az, s.azimuth, "{name} {}", s.id);
        }
    }
    let fl = &layout_from_name("5.1").unwrap().speakers[0];
    assert_eq!((fl.label.as_deref(), fl.azimuth), (Some("M+030"), -30.0));
    let p = fl.position();
    assert!(p.x < 0.0 && p.y > 0.0, "front left is left and in front");
}

#[test]
fn test_roles_for_older_clients() {
    let l = layout_from_name("9.1.6").unwrap();
    let role = |id: &str| l.by_id(id).unwrap().role();
    assert_eq!(role("C"), SpeakerRole::Center);
    assert_eq!(role("LFE"), SpeakerRole::Subwoofer);
    assert_eq!(role("TRR"), SpeakerRole::TopRearRight);
    assert_eq!(role("WL"), SpeakerRole::Custom("WideLeft".into()));
}

/// A speaker as layout model v0.1 wrote it reads as v2, keeping its id.
#[test]
fn test_reads_v0_1_speakers() {
    let json = r#"{"name":"5.1","speakers":[
        {"id":"FL","role":"FrontLeft","position":{"x":-0.5,"y":1.0,"z":0.0},"max_spl_db":110.0,"latency":0.0},
        {"id":"LFE","role":"Subwoofer","position":{"x":0.0,"y":0.0,"z":-0.5},"max_spl_db":120.0,"latency":0.0},
        {"id":"WL","role":{"Custom":"WideLeft"},"position":{"x":-0.866,"y":0.5,"z":0.0},"max_spl_db":110.0,"latency":0.002},
        {"id":"0b5c","role":{"Custom":"custom"},"position":{"x":0.0,"y":-2.0,"z":0.0},"max_spl_db":110.0,"latency":0.0}
    ]}"#;
    let l: SpeakerLayout = serde_json::from_str(json).unwrap();
    assert_eq!(l.ids(), ["FL", "LFE", "WL", "0b5c"]);
    let fl = &l.speakers[0];
    assert_eq!(fl.label.as_deref(), Some("M+030"));
    assert_eq!(fl.name, "Front left");
    assert_eq!(fl.kind, SpeakerKind::FullRange);
    assert!((fl.azimuth - (-26.565)).abs() < 0.01, "{}", fl.azimuth);
    assert!((fl.distance - 1.118).abs() < 0.001);
    let p = fl.position();
    assert!(
        (p.x + 0.5).abs() < 1e-5 && (p.y - 1.0).abs() < 1e-5,
        "{p:?}"
    );
    assert_eq!(l.speakers[1].kind, SpeakerKind::Subwoofer);
    assert_eq!(l.speakers[1].label.as_deref(), Some("LFE1"));
    assert_eq!(l.speakers[2].label.as_deref(), Some("M+060"));
    assert_eq!(l.speakers[2].latency.as_millis(), 2);
    // A v0.1 custom speaker has no standard label; its id becomes its name.
    let custom = &l.speakers[3];
    assert_eq!(
        (custom.label.as_ref(), custom.name.as_str()),
        (None, "0b5c")
    );
    assert!((custom.azimuth.abs() - 180.0).abs() < 1e-3);
    assert_eq!(l.based_on, None);
}

#[test]
fn test_v2_layout_round_trips_through_json() {
    let mut l = layout_from_name("7.1.4").unwrap();
    l.speakers[0].name = "Bookshelf left".into();
    l.speakers[0].azimuth = -27.5;
    l.speakers[0].distance = 2.4;
    let back: SpeakerLayout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
    assert_eq!(back, l);
}

#[test]
fn test_validation() {
    use audio_ninja::layout::LayoutError;
    use audio_ninja::SpeakerDescriptor;
    let speakers = |n: usize| -> Vec<SpeakerDescriptor> {
        (0..n)
            .map(|i| SpeakerDescriptor::new(format!("s{i}"), (i as f32 * 5.0) - 160.0, 0.0, 2.0))
            .collect()
    };
    let layout = |s| SpeakerLayout {
        name: "custom".into(),
        based_on: None,
        speakers: s,
    };
    assert_eq!(layout(speakers(64)).validate(), Ok(()));
    assert_eq!(
        layout(speakers(65)).validate(),
        Err(LayoutError::TooMany(65))
    );
    assert_eq!(layout(vec![]).validate(), Err(LayoutError::Empty));
    let mut dup = speakers(2);
    dup[1].id = "s0".into();
    assert_eq!(
        layout(dup).validate(),
        Err(LayoutError::DuplicateId("s0".into()))
    );
    let mut lbl = speakers(2);
    lbl[0].label = Some("M+030".into());
    lbl[1].label = Some("m+030".into());
    assert!(matches!(
        layout(lbl).validate(),
        Err(LayoutError::DuplicateLabel(_))
    ));
    let mut lfe = speakers(1);
    lfe[0].label = Some("LFE1".into());
    assert!(matches!(
        layout(lfe).validate(),
        Err(LayoutError::LfeNotSubwoofer(_))
    ));
    let mut far = speakers(1);
    far[0].distance = 0.0;
    assert!(matches!(
        layout(far).validate(),
        Err(LayoutError::BadPosition(_))
    ));
    let mut id = speakers(1);
    id[0].id = "front left".into();
    assert!(matches!(layout(id).validate(), Err(LayoutError::BadId(_))));
}

#[test]
fn test_layout_from_name_5_1() {
    let layout = layout_from_name("5.1").expect("5.1 layout should exist");
    assert_eq!(layout.name, "5.1");
    assert_eq!(layout.speakers.len(), 6);
}

#[test]
fn test_downmix_5_1_to_stereo() {
    let input = vec![
        vec![1.0; 100], // FL
        vec![1.0; 100], // FR
        vec![1.0; 100], // C
        vec![0.5; 100], // LFE
        vec![0.5; 100], // SL
        vec![0.5; 100], // SR
    ];

    let output = downmix_channels(&input, 2);
    assert_eq!(output.len(), 2);
    assert_eq!(output[0].len(), 100);
    assert_eq!(output[1].len(), 100);

    // Check center was mixed in
    assert!(output[0][0] > 1.0);
    assert!(output[1][0] > 1.0);
}

#[test]
fn test_upmix_stereo_to_5_1() {
    let input = vec![
        vec![1.0; 100], // L
        vec![1.0; 100], // R
    ];

    let output = upmix_channels(&input, 6);
    assert_eq!(output.len(), 6);

    // Original channels preserved
    assert_eq!(output[0], input[0]);
    assert_eq!(output[1], input[1]);

    // Extra channels are silence
    assert_eq!(output[2][0], 0.0);
    assert_eq!(output[5][0], 0.0);
}

#[test]
fn test_vbap_stereo_center() {
    use audio_ninja::Position3;

    let speakers = layout_from_name("stereo").unwrap().speakers;

    // Object at center should give equal gain to both speakers
    let obj_pos = Position3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };

    let gains = vbap_stereo(&obj_pos, &speakers);
    assert_eq!(gains.len(), 2);

    // Gains should sum to approximately 1.0 (power normalized)
    let sum_squared: f32 = gains.iter().map(|g| g * g).sum();
    assert!((sum_squared - 1.0).abs() < 0.01);
}
