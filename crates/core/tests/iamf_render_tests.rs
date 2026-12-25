// SPDX-License-Identifier: Apache-2.0

//! IAMF rendered for a room (roadmap phase B3): beds, objects and
//! ambisonics on standard and other layouts, mix choice, loudness and
//! headphones. The streams are written here, so what goes in is known
//! exactly.

#![cfg(feature = "iamf")]

#[path = "../../iamf/tests/common/iamf_writer.rs"]
mod iamf_writer;

use audio_ninja::decode::FileDecoder;
use audio_ninja::layout::Label;
use audio_ninja::presets::layout_from_name;
use audio_ninja::spatial::{PositionMap, Spread};
use audio_ninja::{AudioBlock, SpeakerDescriptor};
use iamf_writer::{self as w, Element, Kind, Measured, Mix};

const FRAMES: usize = 9_600;

fn room(name: &str) -> Vec<SpeakerDescriptor> {
    layout_from_name(name).expect(name).speakers
}

fn open(bytes: &[u8]) -> FileDecoder {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.iamf");
    std::fs::write(&path, bytes).unwrap();
    FileDecoder::open(&path).unwrap()
}

fn read_all(dec: &mut FileDecoder) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::new(); dec.info().channels];
    while let Some(b) = dec.read_block(1024).unwrap() {
        for (o, c) in out.iter_mut().zip(b.channels) {
            o.extend(c);
        }
    }
    out
}

/// What each speaker of `room` plays: decoded for it, then placed on it.
fn play(bytes: &[u8], room: &[SpeakerDescriptor]) -> Vec<Vec<f32>> {
    let mut dec = open(bytes);
    dec.set_room(room, false).unwrap();
    let info = dec.info().clone();
    assert_eq!(info.channels, info.channel_labels.len());
    let map = PositionMap::new(&info.channel_labels, room, Spread::Front);
    let input = AudioBlock {
        sample_rate: info.sample_rate,
        channels: read_all(&mut dec),
    };
    let mut out = AudioBlock::silence(0, 0, info.sample_rate);
    map.process(&input, &mut out);
    out.channels
}

/// The gain of `source` in `x`.
fn gain(x: &[f32], source: &[f32]) -> f32 {
    let energy: f32 = source.iter().map(|s| s * s).sum();
    x.iter().zip(source).map(|(a, b)| a * b).sum::<f32>() / energy
}

/// Frequencies that do not correlate over `FRAMES`.
fn voice(i: usize) -> Vec<f32> {
    w::sine(200.0 + 50.0 * i as f32, FRAMES)
}

fn one_mix(elements: Vec<u8>) -> Vec<Mix> {
    vec![Mix {
        id: 7,
        label: None,
        elements,
        loudness: vec![Measured::Speakers(0, -20.0)],
    }]
}

/// 7.1.4 bed, one voice per channel. Returns the voices by label.
fn bed_7_1_4() -> (Vec<u8>, Vec<(Label, Vec<f32>)>) {
    // Coding order: L R, Lss Rss, Lrs Rrs, Ltf Rtf, Ltb Rtb, C, LFE.
    let order = [
        "M+030", "M-030", "M+090", "M-090", "M+135", "M-135", "U+045", "U-045", "U+135", "U-135",
        "M+000", "LFE1",
    ];
    let voices: Vec<_> = order
        .iter()
        .enumerate()
        .map(|(i, l)| (Label::parse(l).unwrap(), voice(i)))
        .collect();
    let bed = Element {
        id: 1,
        kind: Kind::Bed {
            layout: w::L7_1_4,
            coupled: 5,
        },
        channels: voices.iter().map(|(_, v)| v.clone()).collect(),
    };
    (w::write(&[bed], &one_mix(vec![1])), voices)
}

fn at<'a>(room: &[SpeakerDescriptor], out: &'a [Vec<f32>], label: &str) -> &'a [f32] {
    let i = room
        .iter()
        .position(|s| s.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no {label}"));
    &out[i]
}

#[test]
fn a_7_1_4_bed_plays_unchanged_on_7_1_4() {
    let (bytes, voices) = bed_7_1_4();
    let room = room("7.1.4");
    let out = play(&bytes, &room);
    for (i, s) in room.iter().enumerate() {
        let label = Label::parse(s.label.as_deref().unwrap()).unwrap();
        for (l, v) in &voices {
            let want = if *l == label { 1.0 } else { 0.0 };
            let got = gain(&out[i], v);
            assert!((got - want).abs() < 0.01, "{l} on {label}: {got}");
        }
    }
}

#[test]
fn a_7_1_4_bed_folds_onto_5_1_and_stereo() {
    let (bytes, voices) = bed_7_1_4();
    let voice = |l: &str| {
        let l = Label::parse(l).unwrap();
        &voices.iter().find(|(x, _)| *x == l).unwrap().1
    };

    let five = room("5.1");
    let out = play(&bytes, &five);
    assert!(gain(at(&five, &out, "M+030"), voice("M+030")) > 0.95);
    assert!(gain(at(&five, &out, "M+000"), voice("M+000")) > 0.95);
    assert!(gain(at(&five, &out, "LFE1"), voice("LFE1")) > 0.95);
    for v in ["M+090", "M+135"] {
        assert!(gain(at(&five, &out, "M+110"), voice(v)) > 0.5, "{v}");
        assert!(gain(at(&five, &out, "M-110"), voice(v)).abs() < 0.01, "{v}");
    }

    let two = room("2.0");
    let out = play(&bytes, &two);
    let (l, r) = (at(&two, &out, "M+030"), at(&two, &out, "M-030"));
    assert!(gain(l, voice("M+030")) > 0.95 && gain(r, voice("M+030")).abs() < 0.01);
    assert!(gain(r, voice("M-030")) > 0.95 && gain(l, voice("M-030")).abs() < 0.01);
    let centre = (gain(l, voice("M+000")), gain(r, voice("M+000")));
    assert!(
        (centre.0 - centre.1).abs() < 0.01 && centre.0 > 0.6,
        "{centre:?}"
    );
    for v in ["M+090", "M+135", "U+045", "U+135"] {
        assert!(gain(l, voice(v)) > 0.3, "{v}: {}", gain(l, voice(v)));
        assert!(gain(r, voice(v)).abs() < 0.01, "{v}");
    }
}

#[test]
fn a_smaller_bed_is_placed_by_position() {
    // 5.1 on 7.1.4: heights silent, surrounds between sides and backs.
    let bed = Element {
        id: 1,
        kind: Kind::Bed {
            layout: w::L5_1,
            coupled: 2,
        },
        channels: (0..6).map(voice).collect(),
    };
    let bytes = w::write(&[bed], &one_mix(vec![1]));
    let room = room("7.1.4");
    let mut dec = open(&bytes);
    dec.set_room(&room, false).unwrap();
    assert_eq!(dec.info().iamf.as_ref().unwrap().layout, "5.1");
    let out = play(&bytes, &room);
    let left_surround = voice(2);
    let (side, back) = (
        gain(at(&room, &out, "M+090"), &left_surround),
        gain(at(&room, &out, "M+135"), &left_surround),
    );
    assert!(side > 0.5 && back > 0.5, "{side} {back}");
    assert!((side * side + back * back - 1.0).abs() < 0.02);
    assert!(at(&room, &out, "U+045").iter().all(|x| *x == 0.0));
}

#[test]
fn objects_pan_to_the_expected_speakers() {
    let source = w::sine(500.0, FRAMES);
    // (room, azimuth to the left, elevation, speakers that share it)
    let cases: [(&str, i32, i32, &[&str]); 10] = [
        ("2.0", 30, 0, &["M+030"]),
        ("2.0", 0, 0, &["M+030", "M-030"]),
        ("5.1", 0, 0, &["M+000"]),
        ("5.1", -110, 0, &["M-110"]),
        ("5.1", 180, 0, &["M+110", "M-110"]),
        ("7.1.4", 90, 0, &["M+090"]),
        ("7.1.4", -45, 35, &["U-045"]),
        ("7.1.4", 60, 0, &["M+030", "M+090"]),
        ("9.1.6", 60, 0, &["M+060"]),
        ("22.2", 0, 90, &["T+000"]),
    ];
    for (name, az, el, speakers) in cases {
        let room = room(name);
        let out = play(&w::object(az, el, FRAMES), &room);
        let energy = |x: &[f32]| gain(x, &source).powi(2);
        let there: f32 = speakers.iter().map(|l| energy(at(&room, &out, l))).sum();
        let all: f32 = out.iter().map(|x| energy(x)).sum();
        assert!((all - 1.0).abs() < 0.05, "{name} {az} {el}: energy {all}");
        assert!(there > 0.97 * all, "{name} {az} {el}: {there} of {all}");
        for l in speakers {
            let share = energy(at(&room, &out, l)) * speakers.len() as f32;
            assert!((share - 1.0).abs() < 0.1, "{name} {az} {el}: {l} {share}");
        }
    }
}

#[test]
fn objects_find_speakers_that_stand_elsewhere() {
    // A 5.1 room turned a little and without labels, and four corners.
    let mut odd = room("5.1");
    for s in &mut odd {
        s.azimuth += 8.0;
        s.label = None;
    }
    let source = w::sine(500.0, FRAMES);
    for room in [odd, room("quad")] {
        for az in [-170i32, -120, -60, -20, 0, 35, 80, 140] {
            let out = play(&w::object(az, 0, FRAMES), &room);
            let g: Vec<f32> = out.iter().map(|x| gain(x, &source)).collect();
            let energy: f32 = g.iter().map(|g| g * g).sum();
            // Within 2 dB: a sound between two channels that share a speaker
            // adds up there, as in any downmix.
            assert!((0.63..1.6).contains(&energy), "{az}: {g:?}");
            // The loudest speaker is one of the two nearest.
            let distance =
                |s: &SpeakerDescriptor| (s.azimuth + az as f32 + 180.0).rem_euclid(360.0) - 180.0;
            let mut near: Vec<usize> = (0..room.len())
                .filter(|&i| !room[i].is_subwoofer())
                .collect();
            near.sort_by(|&a, &b| {
                distance(&room[a])
                    .abs()
                    .total_cmp(&distance(&room[b]).abs())
            });
            let loudest = (0..g.len()).max_by(|&a, &b| g[a].total_cmp(&g[b])).unwrap();
            assert!(near[..2].contains(&loudest), "{az}: {g:?}");
        }
    }
}

#[test]
fn ambisonics_keep_their_direction() {
    // First order (ACN, SN3D), a plane wave from the left.
    let x = w::sine(500.0, FRAMES);
    let silent = vec![0.0; FRAMES];
    let scene = Element {
        id: 1,
        kind: Kind::Scene,
        channels: vec![x.clone(), x.clone(), silent.clone(), silent],
    };
    let bytes = w::write(&[scene], &one_mix(vec![1]));
    for (name, left, right) in [
        ("2.0", "M+030", "M-030"),
        ("5.1", "M+110", "M-110"),
        ("7.1.4", "M+090", "M-090"),
    ] {
        let room = room(name);
        let out = play(&bytes, &room);
        let (l, r) = (
            gain(at(&room, &out, left), &x),
            gain(at(&room, &out, right), &x),
        );
        assert!(l > 0.2 && l > 2.0 * r.abs(), "{name}: left {l}, right {r}");
    }
}

#[test]
fn a_new_room_carries_on_where_the_old_one_stopped() {
    let bytes = w::object(0, 0, FRAMES);
    let source = w::sine(500.0, FRAMES);
    let mut dec = open(&bytes);
    assert!(dec.set_room(&room("5.1"), false).unwrap());
    assert!(!dec.set_room(&room("5.1"), false).unwrap(), "nothing new");
    let first = dec.read_block(1_500).unwrap().unwrap();
    assert_eq!(first.channels.len(), 6);

    assert!(dec.set_room(&room("7.1.4"), false).unwrap());
    assert_eq!(dec.position(), 1_500);
    assert_eq!(dec.info().total_frames, Some(FRAMES as u64));
    let rest = read_all(&mut dec);
    assert_eq!(rest.len(), 12);
    assert_eq!(rest[2].len(), FRAMES - 1_500);
    let centre: Vec<f32> = first.channels[2].iter().chain(&rest[2]).copied().collect();
    let worst = centre
        .iter()
        .zip(&source)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-3, "seam: {worst}");

    // At the end too.
    assert!(dec.set_room(&room("2.0"), false).unwrap());
    assert!(dec.read_block(100).unwrap().is_none());
    dec.seek(0).unwrap();
    assert_eq!(read_all(&mut dec).len(), 2);
}

/// Two mixes of the same film, and one for headphones.
fn three_mixes() -> Vec<u8> {
    let object = |id, azimuth, i| Element {
        id,
        kind: Kind::Object {
            azimuth,
            elevation: 0,
        },
        channels: vec![voice(i)],
    };
    let ears = Element {
        id: 3,
        kind: Kind::Bed {
            layout: w::BINAURAL,
            coupled: 1,
        },
        channels: vec![voice(2), voice(3)],
    };
    let mix = |id, name, elements, loudness| Mix {
        id,
        label: Some(("en-us", name)),
        elements,
        loudness,
    };
    w::write(
        &[object(1, 30, 0), object(2, -30, 1), ears],
        &[
            mix(
                10,
                "Original",
                vec![1],
                vec![Measured::Speakers(0, -23.0), Measured::Speakers(1, -21.5)],
            ),
            mix(
                11,
                "Commentary",
                vec![2],
                vec![Measured::Speakers(0, -18.0), Measured::Speakers(9, -17.0)],
            ),
            mix(12, "Headphones", vec![3], vec![Measured::Binaural(-19.0)]),
        ],
    )
}

#[test]
fn the_mix_follows_the_room_and_reports_its_loudness() {
    let mut dec = open(&three_mixes());
    let mut mix = |room: &[SpeakerDescriptor], headphones| {
        dec.set_room(room, headphones).unwrap();
        dec.info().iamf.clone().unwrap()
    };
    // The mix measured on 5.1, and the one measured on 7.1.4.
    let five = mix(&room("5.1"), false);
    assert_eq!(five.mix_presentation_id, Some(10));
    assert_eq!(five.loudness_lkfs, Some(-21.5));
    assert_eq!(five.layout, "5.1");
    let names: Vec<_> = five
        .mix_presentations
        .iter()
        .map(|m| (m.id, m.names[0].language.as_str(), m.names[0].name.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            (10, "en-us", "Original"),
            (11, "en-us", "Commentary"),
            (12, "en-us", "Headphones")
        ]
    );
    let seven = mix(&room("7.1.4"), false);
    assert_eq!(seven.mix_presentation_id, Some(11));
    assert_eq!(seven.loudness_lkfs, Some(-17.0));

    let ears = mix(&room("7.1.4"), true);
    assert_eq!(ears.mix_presentation_id, Some(12));
    assert!(ears.binaural);
    assert_eq!(ears.loudness_lkfs, Some(-19.0));
    let out = read_all(&mut dec);
    assert_eq!(out.len(), 2);
    let ears = |ch: usize| [2, 3].map(|v| gain(&out[ch], &voice(v)));
    let (l, r) = (ears(0), ears(1));
    assert!((l[0] - 1.0).abs() < 0.01 && l[1].abs() < 0.01, "{l:?}");
    assert!((r[1] - 1.0).abs() < 0.01 && r[0].abs() < 0.01, "{r:?}");
}

#[test]
fn a_named_mix_stays_chosen() {
    let mut dec = open(&three_mixes());
    dec.set_mix(11).unwrap();
    for name in ["5.1", "2.0"] {
        dec.set_room(&room(name), false).unwrap();
        let iamf = dec.info().iamf.clone().unwrap();
        assert_eq!(iamf.mix_presentation_id, Some(11), "{name}");
    }
    let out = read_all(&mut dec);
    assert!((gain(&out[1], &voice(1)) - 1.0).abs() < 0.01);
    assert!(out[0].iter().all(|x| x.abs() < 1e-3));

    let e = dec.set_mix(99).unwrap_err().to_string();
    assert!(e.contains("99"), "{e}");
    assert_eq!(
        dec.info().iamf.as_ref().unwrap().mix_presentation_id,
        Some(11)
    );
}
