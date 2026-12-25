// SPDX-License-Identifier: Apache-2.0

//! Every preset's angles against the published tables, and the names saved
//! setups rely on.

use std::collections::BTreeMap;

use audio_ninja::layout::Label;
use audio_ninja::presets::{layout_from_name, library, preset_names};

/// Label → (azimuth, elevation), in BS.2051's sign (positive to the left).
type Table = BTreeMap<String, (f32, f32)>;

/// The sound systems of ITU-R BS.2051-3; see the head of the fixture.
fn bs2051() -> BTreeMap<char, Table> {
    let mut systems: BTreeMap<char, Table> = BTreeMap::new();
    let mut current = ' ';
    for line in include_str!("fixtures/bs2051-3.txt").lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["system", letter, _name] => current = letter.chars().next().unwrap(),
            [label, az, el] if !line.starts_with('#') => {
                let at = (az.parse().unwrap(), el.parse().unwrap());
                let old = systems
                    .entry(current)
                    .or_default()
                    .insert(label.to_string(), at);
                assert_eq!(old, None, "{current} {label}");
            }
            _ => assert!(line.is_empty() || line.starts_with('#'), "{line}"),
        }
    }
    assert_eq!(systems.keys().collect::<String>(), "ABCDEFGHIJ");
    systems
}

const FRONT: &[&str] = &["M+030", "M-030", "M+000"];
const WIDES: &[&str] = &["M+060", "M-060"];

/// Speakers of one sound system; an empty list means all of them.
type Part = (char, &'static [&'static str]);

/// Which speakers of which sound systems each preset has.
fn expected() -> Vec<(&'static str, Vec<Part>)> {
    let heights_d: &[&str] = &["U+030", "U-030", "U+110", "U-110"];
    let h_9_1_6: &[&str] = &[
        "M+030", "M-030", "M+060", "M-060", "M+000", "M+090", "M-090", "M+135", "M-135", "U+045",
        "U-045", "U+090", "U-090", "U+135", "U-135", "LFE1",
    ];
    vec![
        // BS.2051 sound systems A to J.
        ("stereo", vec![('A', &[])]),
        ("5.1", vec![('B', &[])]),
        ("5.1.2", vec![('C', &[])]),
        ("5.1.4", vec![('D', &[])]),
        ("5.1.4.1", vec![('E', &[])]),
        ("7.2.3", vec![('F', &[])]),
        ("9.1.4-screen", vec![('G', &[])]),
        ("22.2", vec![('H', &[])]),
        ("7.1", vec![('I', &[])]),
        ("7.1.4", vec![('J', &[])]),
        // IAMF v2.0.0 (and v1.1.0), loudspeaker_layout and
        // expanded_loudspeaker_layout tables, which define these by reference
        // to BS.2051-3.
        ("mono", vec![('B', &["M+000"])]),
        ("3.0", vec![('J', FRONT)]),
        (
            "3.1.2",
            vec![('J', FRONT), ('J', &["LFE1", "U+045", "U-045"])],
        ),
        ("7.1.2", vec![('I', &[]), ('J', &["U+045", "U-045"])]),
        ("9.1.6", vec![('H', h_9_1_6)]),
        // Its bottom rear pair is in no BS.2051 system; see BOTTOM_REAR.
        (
            "7.1.5.4",
            vec![('J', &[]), ('H', &["T+000", "B+045", "B-045"])],
        ),
        // Home theatre extras: BS.2051 speakers in other combinations.
        ("5.1.4-wides", vec![('D', &[]), ('H', WIDES)]),
        ("7.2.4", vec![('J', &[]), ('H', &["LFE2"])]),
        ("9.1.4", vec![('J', &[]), ('H', WIDES)]),
        ("9.2.6", vec![('H', h_9_1_6), ('H', &["LFE2"])]),
        ("9.1-height", vec![('D', &[])]),
        ("10.1-height", vec![('D', &[]), ('H', &["T+000"])]),
        ("11.1-height", vec![('D', &[]), ('H', &["U+000", "T+000"])]),
        (
            "13.1-height",
            vec![('I', &[]), ('D', heights_d), ('H', &["U+000", "T+000"])],
        ),
        // Small rooms.
        ("2.1", vec![('B', &["M+030", "M-030", "LFE1"])]),
        ("3.1", vec![('B', FRONT), ('B', &["LFE1"])]),
    ]
}

/// The bottom rear pair of IAMF's 7.1.5.4, from AOM's libiamf
/// (`olr/object_audio_renderer/layout.c`): the specification names the
/// speakers but gives no angles.
const BOTTOM_REAR: [(&str, (f32, f32)); 2] =
    [("B+135", (135.0, -30.0)), ("B-135", (-135.0, -30.0))];

/// The label this app writes for one of the standard's.
fn our_label(standard: &str) -> &str {
    match standard {
        "UH+180" => "U+180",
        "M+SC" => "M+015",
        "M-SC" => "M-015",
        other => other,
    }
}

#[test]
fn test_every_preset_matches_the_published_tables() {
    let systems = bs2051();
    let mut checked: Vec<&str> = Vec::new();
    for (id, parts) in expected() {
        let mut want = Table::new();
        for (letter, labels) in parts {
            let system = &systems[&letter];
            let all: Vec<&str> = system.keys().map(String::as_str).collect();
            for &l in if labels.is_empty() { &all } else { labels } {
                want.insert(our_label(l).to_string(), system[l]);
            }
        }
        if id == "7.1.5.4" {
            want.extend(BOTTOM_REAR.map(|(l, at)| (l.to_string(), at)));
        }
        let preset = library().find(id).unwrap_or_else(|| panic!("no {id}"));
        // −180 and 180 are the same direction.
        let left = |az: f32| if az == -180.0 { 180.0 } else { -az };
        let got: Table = preset
            .speakers
            .iter()
            .map(|s| (s.label.clone().unwrap(), (left(s.azimuth), s.elevation)))
            .collect();
        assert_eq!(got, want, "{id}");
        assert_eq!(got.len(), preset.speakers.len(), "{id}");
        checked.push(&preset.id);
    }
    // Quad is in no standard: the corners of a square.
    let quad: Vec<(f32, f32)> = library()
        .find("quad")
        .unwrap()
        .speakers
        .iter()
        .map(|s| (s.azimuth, s.elevation))
        .collect();
    assert_eq!(
        quad,
        [(-45.0, 0.0), (45.0, 0.0), (-135.0, 0.0), (135.0, 0.0)]
    );
    checked.push("quad");

    checked.sort_unstable();
    let mut all: Vec<&str> = library().presets.iter().map(|p| p.id.as_str()).collect();
    all.sort_unstable();
    assert_eq!(checked, all, "a preset without a check");
}

/// Saved layouts and routes refer to these names and ids, so they must not
/// change.
#[test]
fn test_names_and_speaker_ids_from_before_the_library() {
    for (names, ids) in [
        (&["stereo", "2.0"][..], "FL FR"),
        (&["2.1"], "FL FR LFE"),
        (&["3.1"], "FL FR C LFE"),
        (&["quad", "4.0"], "FL FR RL RR"),
        (&["5.1"], "FL FR C LFE SL SR"),
        (&["5.1.2"], "FL FR C LFE SL SR TFL TFR"),
        (&["7.1"], "FL FR C LFE SL SR RL RR"),
        (&["7.1.4"], "FL FR C LFE SL SR RL RR TFL TFR TRL TRR"),
        (
            &["9.1.6"],
            "FL FR C LFE SL SR RL RR TFL TFR TRL TRR WL WR TSL TSR",
        ),
    ] {
        for name in names {
            let l = layout_from_name(name).unwrap_or_else(|| panic!("no {name}"));
            assert_eq!(l.ids().join(" "), ids, "{name}");
            assert_eq!(
                (l.name.as_str(), l.based_on.as_deref()),
                (*name, Some(*name))
            );
        }
    }
    assert!(layout_from_name("11.1").is_none());
}

#[test]
fn test_the_layouts_iamf_and_bs2051_name() {
    let ids = |group: &str| {
        library()
            .in_group(group)
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        ids("bs2051"),
        "stereo 5.1 5.1.2 5.1.4 5.1.4.1 7.1 7.1.4 7.2.3 9.1.4-screen 22.2"
    );
    assert_eq!(
        ids("iamf"),
        "mono stereo 3.0 3.1.2 5.1 5.1.2 5.1.4 7.1 7.1.2 7.1.4 7.1.5.4 9.1.6 22.2"
    );
    // The standard's own names work too.
    for (name, id) in [
        ("0+2+0", "stereo"),
        ("0+5+0", "5.1"),
        ("2+5+0", "5.1.2"),
        ("4+5+0", "5.1.4"),
        ("4+5+1", "5.1.4.1"),
        ("3+7+0", "7.2.3"),
        ("4+9+0", "9.1.4-screen"),
        ("9+10+3", "22.2"),
        ("0+7+0", "7.1"),
        ("4+7+0", "7.1.4"),
        ("10.2.9.3", "22.2"),
    ] {
        assert_eq!(library().find(name).unwrap().id, id, "{name}");
    }
}

/// A speaker id stands for one place in every preset, so wiring makes sense
/// after a change of preset.
#[test]
fn test_an_id_is_the_same_place_everywhere() {
    let mut places: BTreeMap<&str, (f32, f32)> = BTreeMap::new();
    for p in &library().presets {
        for s in &p.speakers {
            let first = places.entry(&s.id).or_insert((s.azimuth, s.elevation));
            assert!(
                (first.0 - s.azimuth).abs() <= 25.0 && (first.1 - s.elevation).abs() <= 15.0,
                "{} {}: {first:?}",
                p.id,
                s.id
            );
        }
    }
}

#[test]
fn test_presets_are_well_formed() {
    for name in preset_names() {
        let l = layout_from_name(name).unwrap();
        l.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        for s in &l.speakers {
            let label = Label::parse(s.label.as_deref().unwrap()).unwrap();
            assert_eq!(label.nominal().0, s.azimuth, "{name} {}", s.id);
            assert_eq!(s.is_subwoofer(), s.id.starts_with("LFE"), "{name} {}", s.id);
        }
    }
    for p in &library().presets {
        assert!(!p.source.is_empty() && !p.name.is_empty(), "{}", p.id);
    }
    for g in &library().groups {
        assert!(library().in_group(&g.id).next().is_some(), "{}", g.id);
    }
}
