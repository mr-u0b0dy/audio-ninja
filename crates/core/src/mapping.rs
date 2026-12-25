// SPDX-License-Identifier: Apache-2.0

use crate::{Position3, SpeakerDescriptor, SpeakerKind, SpeakerLayout};

/// Vector Base Amplitude Panning (VBAP) for object positioning.
/// Maps a 3D audio object position to speaker gains using the nearest speaker triangle/pair.
pub fn vbap_stereo(object_pos: &Position3, speakers: &[SpeakerDescriptor]) -> Vec<f32> {
    if speakers.len() < 2 {
        return vec![1.0; speakers.len()];
    }

    let mut gains = vec![0.0; speakers.len()];

    // Simple 2-speaker panning based on azimuth (x-y plane)
    let obj_azimuth = object_pos.x.atan2(object_pos.y);

    // Find the two nearest speakers in azimuth
    let mut best_pair = (0, 1);
    let mut best_score = f32::MAX;

    for i in 0..speakers.len() {
        for j in (i + 1)..speakers.len() {
            let az_i = speakers[i].position().x.atan2(speakers[i].position().y);
            let az_j = speakers[j].position().x.atan2(speakers[j].position().y);

            // Check if object is between these two speakers
            let min_az = az_i.min(az_j);
            let max_az = az_i.max(az_j);

            if obj_azimuth >= min_az && obj_azimuth <= max_az {
                let score = (az_i - obj_azimuth).abs() + (az_j - obj_azimuth).abs();
                if score < best_score {
                    best_score = score;
                    best_pair = (i, j);
                }
            }
        }
    }

    let (i, j) = best_pair;
    let az_i = speakers[i].position().x.atan2(speakers[i].position().y);
    let az_j = speakers[j].position().x.atan2(speakers[j].position().y);

    // Linear panning between the two speakers
    let span = (az_j - az_i).abs();
    if span > 0.0 {
        let t = ((obj_azimuth - az_i) / span).clamp(0.0, 1.0);
        gains[i] = (1.0 - t).sqrt();
        gains[j] = t.sqrt();
    } else {
        gains[i] = 1.0;
    }

    gains
}

/// Downmix N channels to M channels using basic rules.
pub fn downmix_channels(input: &[Vec<f32>], target_count: usize) -> Vec<Vec<f32>> {
    if input.is_empty() || target_count == 0 {
        return vec![];
    }

    let frame_len = input[0].len();

    if input.len() == target_count {
        return input.to_vec();
    }

    if input.len() > target_count {
        // Simple truncation or mix
        if target_count == 2 && input.len() >= 5 {
            // 5.1 to stereo: FL+C/2, FR+C/2
            let mut left = input[0].clone();
            let mut right = input[1].clone();

            if input.len() > 2 {
                // Add center to both
                for i in 0..frame_len {
                    left[i] += input[2][i] * 0.707;
                    right[i] += input[2][i] * 0.707;
                }
            }

            return vec![left, right];
        }

        return input[..target_count].to_vec();
    }

    // Upmix: pad with silence
    let mut output = input.to_vec();
    while output.len() < target_count {
        output.push(vec![0.0; frame_len]);
    }
    output
}

/// Upmix M channels to N channels with simple duplication or silence.
pub fn upmix_channels(input: &[Vec<f32>], target_count: usize) -> Vec<Vec<f32>> {
    downmix_channels(input, target_count)
}

/// Preset speakers: `(id, name, label, azimuth, elevation)`, azimuth in the
/// app's convention (positive to the right). Ids are the ones v0.1 used, so
/// routes saved against them keep working.
type PresetSpeaker = (&'static str, &'static str, &'static str, f32, f32);

const FRONT: [PresetSpeaker; 2] = [
    ("FL", "Front left", "M+030", -30.0, 0.0),
    ("FR", "Front right", "M-030", 30.0, 0.0),
];
const CENTRE: PresetSpeaker = ("C", "Centre", "M+000", 0.0, 0.0);
const LFE: PresetSpeaker = ("LFE", "Subwoofer", "LFE1", -45.0, -30.0);
const SIDES_5_1: [PresetSpeaker; 2] = [
    ("SL", "Side left", "M+110", -110.0, 0.0),
    ("SR", "Side right", "M-110", 110.0, 0.0),
];
const SIDES_7_1: [PresetSpeaker; 2] = [
    ("SL", "Side left", "M+090", -90.0, 0.0),
    ("SR", "Side right", "M-090", 90.0, 0.0),
];
const REARS: [PresetSpeaker; 2] = [
    ("RL", "Rear left", "M+135", -135.0, 0.0),
    ("RR", "Rear right", "M-135", 135.0, 0.0),
];
const TOP_FRONT: [PresetSpeaker; 2] = [
    ("TFL", "Top front left", "U+045", -45.0, 45.0),
    ("TFR", "Top front right", "U-045", 45.0, 45.0),
];
const TOP_REAR: [PresetSpeaker; 2] = [
    ("TRL", "Top rear left", "U+135", -135.0, 45.0),
    ("TRR", "Top rear right", "U-135", 135.0, 45.0),
];
const WIDES: [PresetSpeaker; 2] = [
    ("WL", "Wide left", "M+060", -60.0, 0.0),
    ("WR", "Wide right", "M-060", 60.0, 0.0),
];
const TOP_SIDES: [PresetSpeaker; 2] = [
    ("TSL", "Top side left", "U+090", -90.0, 45.0),
    ("TSR", "Top side right", "U-090", 90.0, 45.0),
];

/// The preset names [`layout_from_name`] knows (aliases included).
pub const PRESET_NAMES: &[&str] = &[
    "stereo", "2.0", "2.1", "3.1", "quad", "4.0", "5.1", "5.1.2", "7.1", "7.1.4", "9.1.6",
];

fn preset_speakers(name: &str) -> Option<Vec<PresetSpeaker>> {
    let mut v: Vec<PresetSpeaker> = Vec::new();
    match name {
        "2.0" | "stereo" => v.extend(FRONT),
        "2.1" => {
            v.extend(FRONT);
            v.push(LFE);
        }
        "3.1" => {
            v.extend(FRONT);
            v.extend([CENTRE, LFE]);
        }
        "4.0" | "quad" => v.extend([
            ("FL", "Front left", "M+045", -45.0, 0.0),
            ("FR", "Front right", "M-045", 45.0, 0.0),
            REARS[0],
            REARS[1],
        ]),
        "5.1" | "5.1.2" => {
            v.extend(FRONT);
            v.extend([CENTRE, LFE]);
            v.extend(SIDES_5_1);
            if name == "5.1.2" {
                v.extend(TOP_FRONT);
            }
        }
        "7.1" | "7.1.4" | "9.1.6" => {
            v.extend(FRONT);
            v.extend([CENTRE, LFE]);
            v.extend(SIDES_7_1);
            v.extend(REARS);
            if name != "7.1" {
                v.extend(TOP_FRONT);
                v.extend(TOP_REAR);
            }
            if name == "9.1.6" {
                v.extend(WIDES);
                v.extend(TOP_SIDES);
            }
        }
        _ => return None,
    }
    Some(v)
}

/// Map ITU layout names to speaker layouts. Every speaker gets its v0.1 id,
/// a name, its ITU-R BS.2051 label and its nominal position at 1 m; the
/// layout records the preset in `based_on`.
pub fn layout_from_name(name: &str) -> Option<SpeakerLayout> {
    let speakers = preset_speakers(name)?
        .into_iter()
        .map(|(id, display, label, azimuth, elevation)| {
            let sub = label.starts_with("LFE");
            SpeakerDescriptor {
                id: id.into(),
                name: display.into(),
                label: Some(label.into()),
                kind: if sub {
                    SpeakerKind::Subwoofer
                } else {
                    SpeakerKind::FullRange
                },
                azimuth,
                elevation,
                distance: crate::layout::DEFAULT_DISTANCE_M,
                max_spl_db: if sub { 120.0 } else { 110.0 },
                latency: std::time::Duration::ZERO,
            }
        })
        .collect();

    Some(SpeakerLayout {
        name: name.into(),
        based_on: Some(name.into()),
        speakers,
    })
}
