// SPDX-License-Identifier: Apache-2.0

//! Panning between two speakers, and layouts by preset name.

use crate::{Position3, SpeakerDescriptor, SpeakerLayout};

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

/// The layout a preset name stands for; see [`crate::presets`].
pub fn layout_from_name(name: &str) -> Option<SpeakerLayout> {
    crate::presets::layout_from_name(name)
}
