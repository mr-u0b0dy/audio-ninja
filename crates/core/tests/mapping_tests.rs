// SPDX-License-Identifier: Apache-2.0

use audio_ninja::mapping::*;
use audio_ninja::SpeakerRole;

#[test]
fn test_layout_from_name_stereo() {
    let layout = layout_from_name("stereo").expect("stereo layout should exist");
    assert_eq!(layout.name, "stereo");
    assert_eq!(layout.speakers.len(), 2);
    assert_eq!(layout.speakers[0].role, SpeakerRole::FrontLeft);
    assert_eq!(layout.speakers[1].role, SpeakerRole::FrontRight);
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
