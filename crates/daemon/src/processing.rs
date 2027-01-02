// SPDX-License-Identifier: Apache-2.0

//! Processing settings exposed at `/api/v1/processing` and applied to the
//! engine's [`ReferenceRenderer`].
//!
//! The volume is applied by the engine after the renderer, so it never
//! changes what the loudness measurement sees. The limiter knows of it only
//! where the tone is turned up.

use audio_ninja::hrtf::{Head, HeadphoneProfile};
use audio_ninja::loudness::LoudnessTarget;
use audio_ninja::render::{DRCPreset, ReferenceRenderer};
use audio_ninja::spatial::Spread;
use audio_ninja::tone::ToneSettings;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::ears::EarsSetting;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoudnessSetting {
    Television,
    StreamingMusic,
    FilmTheatrical,
    FilmHome,
    Custom { lufs: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrcSetting {
    Speech,
    Music,
    Cinema,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessingConfig {
    /// Loudness normalization target; `None` disables it.
    pub loudness: Option<LoudnessSetting>,
    /// Dynamic range compression preset; `None` disables it.
    pub drc: Option<DrcSetting>,
    /// Limiter headroom below full scale, in dB.
    pub headroom_db: f32,
    /// Downmix to binaural stereo for headphones.
    pub binaural: bool,
    /// Whose ears headphones play for: here, and on the network speakers that
    /// ask for a headphone mix.
    pub ears: EarsSetting,
    /// Playback volume in dB (0 is full; at the bottom of the range the
    /// output is silent). Not applied to the test tone or calibration.
    pub volume_db: f32,
    /// Whether stereo and mono content plays on the front speakers only or
    /// fills the room.
    pub spread: Spread,
    /// Bass, treble and equalizer, to the listener's taste. What calibration
    /// corrects for the room is kept with the routes instead.
    pub tone: ToneSettings,
}

impl Default for ProcessingConfig {
    fn default() -> Self {
        Self {
            loudness: None,
            drc: None,
            headroom_db: 3.0,
            binaural: false,
            ears: EarsSetting::default(),
            volume_db: 0.0,
            spread: Spread::Front,
            tone: ToneSettings::default(),
        }
    }
}

/// The volume of a new setup: quiet enough that the first title does not come
/// out at full level, loud enough to hear.
pub const NEW_SETUP_VOLUME_DB: f32 = -20.0;

pub const HEADROOM_RANGE_DB: std::ops::RangeInclusive<f32> = 0.1..=20.0;
pub const CUSTOM_LUFS_RANGE: std::ops::RangeInclusive<f32> = -40.0..=0.0;
pub const VOLUME_RANGE_DB: std::ops::RangeInclusive<f32> = -80.0..=0.0;

impl ProcessingConfig {
    /// What a daemon without a saved setup starts with. A setup file without a
    /// volume is an older one, and plays at full volume as it did.
    pub fn for_new_setup() -> Self {
        Self {
            volume_db: NEW_SETUP_VOLUME_DB,
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.headroom_db.is_finite() || !HEADROOM_RANGE_DB.contains(&self.headroom_db) {
            return Err(format!(
                "headroom_db must be between {} and {}",
                HEADROOM_RANGE_DB.start(),
                HEADROOM_RANGE_DB.end()
            ));
        }
        if !self.volume_db.is_finite() || !VOLUME_RANGE_DB.contains(&self.volume_db) {
            return Err(format!(
                "volume_db must be between {} and {}",
                VOLUME_RANGE_DB.start(),
                VOLUME_RANGE_DB.end()
            ));
        }
        if let Some(LoudnessSetting::Custom { lufs }) = &self.loudness {
            if !lufs.is_finite() || !CUSTOM_LUFS_RANGE.contains(lufs) {
                return Err(format!(
                    "custom loudness must be between {} and {} LUFS",
                    CUSTOM_LUFS_RANGE.start(),
                    CUSTOM_LUFS_RANGE.end()
                ));
            }
        }
        self.tone.validate()
    }

    /// The volume as a linear gain; 0 at the bottom of the range.
    pub fn volume_gain(&self) -> f32 {
        if self.volume_db <= *VOLUME_RANGE_DB.start() {
            0.0
        } else {
            10f32.powf(self.volume_db / 20.0)
        }
    }

    /// Set `renderer` up. `head` is the one that `ears` stands for.
    pub fn apply(&self, renderer: &mut ReferenceRenderer, head: Head) {
        match &self.loudness {
            Some(setting) => renderer.set_loudness_target(match setting {
                LoudnessSetting::Television => LoudnessTarget::Television,
                LoudnessSetting::StreamingMusic => LoudnessTarget::StreamingMusic,
                LoudnessSetting::FilmTheatrical => LoudnessTarget::FilmTheatrical,
                LoudnessSetting::FilmHome => LoudnessTarget::FilmHome,
                LoudnessSetting::Custom { lufs } => LoudnessTarget::Custom(*lufs),
            }),
            None => renderer.disable_loudness_normalization(),
        }

        match self.drc {
            Some(DrcSetting::Speech) => renderer.apply_drc_preset(DRCPreset::Speech),
            Some(DrcSetting::Music) => renderer.apply_drc_preset(DRCPreset::Music),
            Some(DrcSetting::Cinema) => renderer.apply_drc_preset(DRCPreset::Cinema),
            None => renderer.disable_drc(),
        }

        renderer.set_tone(&self.tone);
        renderer.set_headroom_db(self.headroom_db);

        renderer.set_head(head);
        if self.binaural {
            if !renderer.has_binaural() {
                if let Err(e) = renderer.enable_binaural(HeadphoneProfile::Flat) {
                    warn!("could not enable binaural rendering: {e}");
                }
            }
        } else {
            renderer.disable_binaural();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_is_valid_and_neutral() {
        let cfg = ProcessingConfig::default();
        assert!(cfg.validate().is_ok());
        assert!(cfg.loudness.is_none());
        assert!(cfg.drc.is_none());
        assert_eq!(cfg.headroom_db, 3.0);
        assert_eq!(cfg.volume_db, 0.0);
        assert_eq!(cfg.volume_gain(), 1.0);
    }

    #[test]
    fn test_volume_range_and_gain() {
        let at = |db: f32| ProcessingConfig {
            volume_db: db,
            ..Default::default()
        };
        assert!(at(-80.0).validate().is_ok());
        assert!(at(1.0).validate().is_err());
        assert!(at(-81.0).validate().is_err());
        assert!(at(f32::NAN).validate().is_err());
        assert!((at(-6.0).volume_gain() - 0.501_187).abs() < 1e-5);
        assert_eq!(at(-80.0).volume_gain(), 0.0, "the bottom mutes");
        // Older settings files have no volume: full volume.
        let old: ProcessingConfig = serde_json::from_str(r#"{"headroom_db": 3.0}"#).unwrap();
        assert_eq!(old.volume_db, 0.0);
    }

    #[test]
    fn test_spread_is_front_unless_set() {
        // Older settings files have no spread.
        let old: ProcessingConfig = serde_json::from_str(r#"{"headroom_db": 3.0}"#).unwrap();
        assert_eq!(old.spread, Spread::Front);
        let cfg: ProcessingConfig = serde_json::from_str(r#"{"spread": "fill"}"#).unwrap();
        assert_eq!(cfg.spread, Spread::Fill);
        assert!(serde_json::from_str::<ProcessingConfig>(r#"{"spread": "wide"}"#).is_err());
    }

    #[test]
    fn test_ears_are_measured_unless_set() {
        // Older settings files don't say.
        let old: ProcessingConfig = serde_json::from_str(r#"{"binaural": true}"#).unwrap();
        assert_eq!(old.ears, EarsSetting::Measured);
        let cfg: ProcessingConfig = serde_json::from_str(r#"{"ears": "model"}"#).unwrap();
        assert_eq!(cfg.ears, EarsSetting::Model);
        assert!(serde_json::from_str::<ProcessingConfig>(r#"{"ears": "mine"}"#).is_err());
    }

    #[test]
    fn test_tone_is_flat_unless_set() {
        // Older settings files have no tone.
        let old: ProcessingConfig = serde_json::from_str(r#"{"headroom_db": 3.0}"#).unwrap();
        assert_eq!(old.tone, ToneSettings::default());
        let cfg: ProcessingConfig =
            serde_json::from_str(r#"{"tone": {"bass_db": 4, "treble_db": 40}}"#).unwrap();
        assert_eq!((cfg.tone.enabled, cfg.tone.bass_db), (true, 4.0));
        assert!(cfg.validate().unwrap_err().contains("treble_db"));
    }

    #[test]
    fn test_rejects_out_of_range() {
        let cfg = ProcessingConfig {
            headroom_db: 50.0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        let cfg = ProcessingConfig {
            loudness: Some(LoudnessSetting::Custom { lufs: 5.0 }),
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn test_json_shape() {
        let cfg: ProcessingConfig =
            serde_json::from_str(r#"{"loudness":{"custom":{"lufs":-16}},"drc":"music"}"#).unwrap();
        assert_eq!(cfg.loudness, Some(LoudnessSetting::Custom { lufs: -16.0 }));
        assert_eq!(cfg.drc, Some(DrcSetting::Music));
        assert_eq!(cfg.headroom_db, 3.0);

        let cfg: ProcessingConfig = serde_json::from_str(r#"{"loudness":"television"}"#).unwrap();
        assert_eq!(cfg.loudness, Some(LoudnessSetting::Television));
    }

    #[test]
    fn test_apply_toggles_binaural() {
        let mut r = ReferenceRenderer::new(48000);
        ProcessingConfig {
            binaural: true,
            ..Default::default()
        }
        .apply(&mut r, Head::standard());
        assert!(r.has_binaural());
        ProcessingConfig::default().apply(&mut r, Head::Sphere);
        assert!(!r.has_binaural());
    }
}
