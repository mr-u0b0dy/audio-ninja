// SPDX-License-Identifier: Apache-2.0

#[cfg(feature = "anc")]
pub mod anti_noise;
pub mod artwork;
pub mod auracast;
pub mod bass;
pub mod battery;
pub mod calibration;
pub mod codecs;
#[cfg(feature = "audio-backends")]
mod cpal_devices;
pub mod decode;
pub mod denoise;
#[cfg(any(test, feature = "audio-backends"))]
mod device_names;
pub mod dsp;
pub mod dspconfig;
pub mod flac;
pub mod hoa;
pub mod hrtf;
pub mod input;
pub mod latency;
pub mod layout;
pub mod listener;
pub mod live;
pub mod loudness;
pub mod mapping;
pub mod measure;
pub mod meter;
pub mod microphone;
pub mod netstream;
pub mod opus;
pub mod output;
pub mod placement;
pub mod presets;
pub mod ptp;
pub mod receiver;
pub mod render;
pub mod resample;
pub mod room_noise;
pub mod router;
pub mod seat;
pub mod sink;
pub mod spatial;
pub mod speaker;
pub mod system_audio;
pub mod tags;
pub mod timesync;
pub mod tone;
pub mod vbap;
#[cfg(all(target_os = "windows", feature = "audio-backends"))]
mod windows_devices;

pub use audio_ninja_proto::{clock, speaker_proto};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SpeakerRole {
    FrontLeft,
    FrontRight,
    Center,
    Subwoofer,
    SideLeft,
    SideRight,
    RearLeft,
    RearRight,
    FrontHeightLeft,
    FrontHeightRight,
    RearHeightLeft,
    RearHeightRight,
    TopFrontLeft,
    TopFrontRight,
    TopRearLeft,
    TopRearRight,
    Custom(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// What a speaker plays: the full range, or only the bass (a subwoofer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerKind {
    #[default]
    FullRange,
    Subwoofer,
}

/// One speaker of a layout (layout model v2).
///
/// `id` is the speaker's stable key: routes, calibration results and meters
/// refer to it, so it stays the same when the speaker is renamed or moved.
/// Positions are seen from the listening position: `azimuth` in degrees,
/// 0 straight ahead and positive to the **right** (clockwise from above),
/// −180..=180; `elevation` in degrees, positive up; `distance` in metres.
/// The optional `label` uses ITU-R BS.2051 naming (`M+030`, `U-045`, `T+000`,
/// `LFE1`), where the sign is the other way round: `M+030` is front left,
/// azimuth −30.
///
/// Reads the v0.1 shape too (`role` plus a Cartesian `position`), so saved
/// setups from before layout model v2 load unchanged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "layout::SpeakerRepr")]
pub struct SpeakerDescriptor {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub kind: SpeakerKind,
    pub azimuth: f32,
    pub elevation: f32,
    pub distance: f32,
    pub max_spl_db: f32,
    #[serde(serialize_with = "duration_serde::serialize")]
    pub latency: Duration,
}

impl SpeakerDescriptor {
    /// A full-range speaker at the given position, named after its id.
    pub fn new(id: impl Into<String>, azimuth: f32, elevation: f32, distance: f32) -> Self {
        let id = id.into();
        Self {
            name: id.clone(),
            id,
            label: None,
            kind: SpeakerKind::FullRange,
            azimuth,
            elevation,
            distance,
            max_spl_db: layout::DEFAULT_MAX_SPL_DB,
            latency: Duration::ZERO,
        }
    }

    /// Position in metres: x to the right, y to the front, z up.
    pub fn position(&self) -> Position3 {
        layout::spherical_to_cartesian(self.azimuth, self.elevation, self.distance)
    }

    /// Move the speaker to a Cartesian position (x right, y front, z up).
    pub fn set_position(&mut self, p: Position3) {
        (self.azimuth, self.elevation, self.distance) = layout::cartesian_to_spherical(p);
    }

    /// The v0.1 role this speaker corresponds to, from its label and kind.
    /// Kept for clients written before layout model v2.
    pub fn role(&self) -> SpeakerRole {
        layout::role_for(self)
    }

    pub fn is_subwoofer(&self) -> bool {
        self.kind == SpeakerKind::Subwoofer
    }
}

mod duration_serde {
    use serde::{Serialize, Serializer};
    use std::time::Duration;

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        duration.as_secs_f64().serialize(serializer)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeakerLayout {
    pub name: String,
    /// The preset this layout started from, if any (`"5.1"`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
    pub speakers: Vec<SpeakerDescriptor>,
}

impl SpeakerLayout {
    pub fn by_id(&self, id: &str) -> Option<&SpeakerDescriptor> {
        self.speakers.iter().find(|s| s.id == id)
    }

    pub fn stereo() -> Self {
        crate::mapping::layout_from_name("stereo").expect("stereo layout")
    }

    pub fn surround_5_1() -> Self {
        crate::mapping::layout_from_name("5.1").expect("5.1 layout")
    }

    pub fn surround_7_1() -> Self {
        crate::mapping::layout_from_name("7.1").expect("7.1 layout")
    }

    pub fn immersive_7_1_4() -> Self {
        crate::mapping::layout_from_name("7.1.4").expect("7.1.4 layout")
    }

    /// The old name of [`SpeakerLayout::immersive_7_1_4`]. Goes away after one
    /// release.
    #[deprecated(since = "0.2.0", note = "use `immersive_7_1_4`")]
    pub fn atmos_7_1_4() -> Self {
        Self::immersive_7_1_4()
    }

    pub fn immersive_9_1_6() -> Self {
        crate::mapping::layout_from_name("9.1.6").expect("9.1.6 layout")
    }

    /// Create layout from a preset name string.
    pub fn from_preset(name: &str) -> Option<Self> {
        crate::mapping::layout_from_name(name)
    }

    /// Check the layout before it is used: 1 to [`layout::MAX_SPEAKERS`]
    /// speakers, unique valid ids, valid unique labels, sane positions.
    pub fn validate(&self) -> Result<(), layout::LayoutError> {
        layout::validate(self)
    }

    /// The speaker ids, in layout order.
    pub fn ids(&self) -> Vec<String> {
        self.speakers.iter().map(|s| s.id.clone()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioBlock {
    pub sample_rate: u32,
    pub channels: Vec<Vec<f32>>, // channel-major interleaving: channels[channel][frame]
}

impl AudioBlock {
    pub fn silence(channels: usize, frames: usize, sample_rate: u32) -> Self {
        Self {
            sample_rate,
            channels: vec![vec![0.0; frames]; channels],
        }
    }

    pub fn frame_len(&self) -> usize {
        self.channels.first().map(|c| c.len()).unwrap_or(0)
    }
}
