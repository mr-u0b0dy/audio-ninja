// SPDX-License-Identifier: Apache-2.0

//! Layout model v2: speaker labels, positions, validation, and reading
//! layouts saved before v2.
//!
//! Azimuths here use the app's convention (positive to the right). ITU-R
//! BS.2051 labels count the other way (`M+030` is on the left), so a label's
//! angle is the negative of its azimuth.

use std::fmt;
use std::time::Duration;

use serde::Deserialize;

use crate::{Position3, SpeakerDescriptor, SpeakerKind, SpeakerLayout, SpeakerRole};

/// Most speakers one layout may hold.
pub const MAX_SPEAKERS: usize = 64;
/// Longest speaker id or name, in characters.
pub const MAX_ID_LEN: usize = 64;
/// Speakers further away than this are taken for a typo.
pub const MAX_DISTANCE_M: f32 = 100.0;
/// Maximum SPL a speaker gets when nothing says otherwise.
pub const DEFAULT_MAX_SPL_DB: f32 = 110.0;
/// Distance a speaker gets when only its direction is known.
pub const DEFAULT_DISTANCE_M: f32 = 1.0;

/// Height layer of an ITU-R BS.2051 label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Ear height (`M`).
    Middle,
    /// Upper layer (`U`).
    Upper,
    /// Straight above the listener (`T+000`).
    Top,
    /// Below ear height (`B`).
    Bottom,
}

/// A parsed ITU-R BS.2051 speaker label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// A layer and an angle in BS.2051 sign (positive to the left), -180..=180.
    Position { layer: Layer, angle: i32 },
    /// Low-frequency effects channel `LFE<n>`, n = 1..=4.
    Lfe(u8),
}

impl Label {
    /// Parse `M+030`, `U-110`, `T+000`, `B+045`, `LFE1` … `LFE4`.
    /// Letters may be lower case. Angles have three digits and a sign
    /// (`M+000` and `M+180` included).
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().to_ascii_uppercase();
        if let Some(n) = t.strip_prefix("LFE") {
            return match n {
                "1" | "2" | "3" | "4" => Some(Label::Lfe(n.parse().ok()?)),
                _ => None,
            };
        }
        let b = t.as_bytes();
        if b.len() != 5 || !b[2..].iter().all(u8::is_ascii_digit) {
            return None;
        }
        let layer = match b[0] {
            b'M' => Layer::Middle,
            b'U' => Layer::Upper,
            b'T' => Layer::Top,
            b'B' => Layer::Bottom,
            _ => return None,
        };
        let magnitude: i32 = t[2..].parse().ok()?;
        let angle = match b[1] {
            b'+' => magnitude,
            b'-' => -magnitude,
            _ => return None,
        };
        if magnitude > 180 || (layer == Layer::Top && magnitude != 0) {
            return None;
        }
        Some(Label::Position { layer, angle })
    }

    /// Nominal `(azimuth, elevation)` of the label in the app's convention.
    /// Elevations: middle 0°, upper 30°, top 90°, bottom −30°; `LFE1` sits
    /// front left and `LFE2` front right at −30°, as in BS.2051's 22.2
    /// system (`LFE3`/`LFE4` behind them).
    pub fn nominal(self) -> (f32, f32) {
        match self {
            Label::Position { layer, angle } => {
                let el = match layer {
                    Layer::Middle => 0.0,
                    Layer::Upper => 30.0,
                    Layer::Top => 90.0,
                    Layer::Bottom => -30.0,
                };
                (-(angle as f32), el)
            }
            Label::Lfe(1) => (-45.0, -30.0),
            Label::Lfe(2) => (45.0, -30.0),
            Label::Lfe(3) => (-135.0, -30.0),
            Label::Lfe(_) => (135.0, -30.0),
        }
    }

    pub fn is_lfe(self) -> bool {
        matches!(self, Label::Lfe(_))
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Label::Lfe(n) => write!(f, "LFE{n}"),
            Label::Position { layer, angle } => {
                let l = match layer {
                    Layer::Middle => 'M',
                    Layer::Upper => 'U',
                    Layer::Top => 'T',
                    Layer::Bottom => 'B',
                };
                let sign = if *angle < 0 { '-' } else { '+' };
                write!(f, "{l}{sign}{:03}", angle.abs())
            }
        }
    }
}

/// Written as its text (`"M+030"`).
impl serde::Serialize for Label {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// Why a layout was refused.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum LayoutError {
    #[error("a layout needs at least one speaker")]
    Empty,
    #[error("a layout can hold at most {MAX_SPEAKERS} speakers, not {0}")]
    TooMany(usize),
    #[error("speaker id {0:?} is not valid: use 1 to {MAX_ID_LEN} letters, digits, '-', '_' or '.', starting with a letter or digit")]
    BadId(String),
    #[error("speaker id {0:?} is used twice")]
    DuplicateId(String),
    #[error("speaker {0}: the name must be 1 to {MAX_ID_LEN} characters")]
    BadName(String),
    #[error(
        "speaker {id}: {label:?} is not an ITU-R BS.2051 label (like M+030, U-045, T+000 or LFE1)"
    )]
    BadLabel { id: String, label: String },
    #[error("label {0} is used by two speakers")]
    DuplicateLabel(String),
    #[error("speaker {0}: an LFE label belongs to a subwoofer")]
    LfeNotSubwoofer(String),
    #[error("speaker {0}: azimuth must be -180 to 180, elevation -90 to 90, distance above 0 and at most {MAX_DISTANCE_M} m")]
    BadPosition(String),
    #[error("speaker {0}: max SPL must be a number")]
    BadSpl(String),
}

/// Is `id` a valid speaker id (a slug)?
pub fn is_valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && id.len() <= MAX_ID_LEN
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Check a layout; see [`SpeakerLayout::validate`].
pub fn validate(layout: &SpeakerLayout) -> Result<(), LayoutError> {
    let n = layout.speakers.len();
    if n == 0 {
        return Err(LayoutError::Empty);
    }
    if n > MAX_SPEAKERS {
        return Err(LayoutError::TooMany(n));
    }
    let mut ids = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::new();
    for s in &layout.speakers {
        if !is_valid_id(&s.id) {
            return Err(LayoutError::BadId(s.id.clone()));
        }
        if !ids.insert(s.id.as_str()) {
            return Err(LayoutError::DuplicateId(s.id.clone()));
        }
        let name_len = s.name.trim().chars().count();
        if name_len == 0 || s.name.chars().count() > MAX_ID_LEN {
            return Err(LayoutError::BadName(s.id.clone()));
        }
        if let Some(text) = &s.label {
            let label = Label::parse(text).ok_or_else(|| LayoutError::BadLabel {
                id: s.id.clone(),
                label: text.clone(),
            })?;
            if !labels.insert(label.to_string()) {
                return Err(LayoutError::DuplicateLabel(label.to_string()));
            }
            if label.is_lfe() && s.kind != SpeakerKind::Subwoofer {
                return Err(LayoutError::LfeNotSubwoofer(s.id.clone()));
            }
        }
        let ok = s.azimuth.is_finite()
            && (-180.0..=180.0).contains(&s.azimuth)
            && s.elevation.is_finite()
            && (-90.0..=90.0).contains(&s.elevation)
            && s.distance.is_finite()
            && s.distance > 0.0
            && s.distance <= MAX_DISTANCE_M;
        if !ok {
            return Err(LayoutError::BadPosition(s.id.clone()));
        }
        if !s.max_spl_db.is_finite() {
            return Err(LayoutError::BadSpl(s.id.clone()));
        }
    }
    Ok(())
}

/// Wrap an azimuth into −180..=180.
pub fn wrap_azimuth(az: f32) -> f32 {
    let mut a = az % 360.0;
    if a > 180.0 {
        a -= 360.0;
    } else if a < -180.0 {
        a += 360.0;
    }
    a
}

/// (azimuth°, elevation°, distance) → x right, y front, z up.
pub fn spherical_to_cartesian(azimuth: f32, elevation: f32, distance: f32) -> Position3 {
    let (az, el) = (azimuth.to_radians(), elevation.to_radians());
    Position3 {
        x: distance * az.sin() * el.cos(),
        y: distance * az.cos() * el.cos(),
        z: distance * el.sin(),
    }
}

/// x right, y front, z up → (azimuth°, elevation°, distance).
pub fn cartesian_to_spherical(p: Position3) -> (f32, f32, f32) {
    let horizontal = p.x.hypot(p.y);
    let distance = horizontal.hypot(p.z);
    if distance == 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let azimuth = if horizontal == 0.0 {
        0.0
    } else {
        p.x.atan2(p.y).to_degrees()
    };
    (azimuth, p.z.atan2(horizontal).to_degrees(), distance)
}

/// Label, display name and kind a v0.1 role stands for.
fn role_info(role: &SpeakerRole) -> Option<(&'static str, &'static str)> {
    use SpeakerRole::*;
    Some(match role {
        FrontLeft => ("M+030", "Front left"),
        FrontRight => ("M-030", "Front right"),
        Center => ("M+000", "Centre"),
        Subwoofer => ("LFE1", "Subwoofer"),
        SideLeft => ("M+110", "Side left"),
        SideRight => ("M-110", "Side right"),
        RearLeft => ("M+135", "Rear left"),
        RearRight => ("M-135", "Rear right"),
        FrontHeightLeft => ("U+030", "Front height left"),
        FrontHeightRight => ("U-030", "Front height right"),
        RearHeightLeft => ("U+110", "Rear height left"),
        RearHeightRight => ("U-110", "Rear height right"),
        TopFrontLeft => ("U+045", "Top front left"),
        TopFrontRight => ("U-045", "Top front right"),
        TopRearLeft => ("U+135", "Top rear left"),
        TopRearRight => ("U-135", "Top rear right"),
        Custom(name) => match name.as_str() {
            "WideLeft" => ("M+060", "Wide left"),
            "WideRight" => ("M-060", "Wide right"),
            "TopSideLeft" => ("U+090", "Top side left"),
            "TopSideRight" => ("U-090", "Top side right"),
            _ => return None,
        },
    })
}

/// The v0.1 role for a speaker; see [`SpeakerDescriptor::role`].
pub(crate) fn role_for(s: &SpeakerDescriptor) -> SpeakerRole {
    use SpeakerRole::*;
    if s.kind == SpeakerKind::Subwoofer {
        return Subwoofer;
    }
    let label = s
        .label
        .as_deref()
        .and_then(Label::parse)
        .map(|l| l.to_string());
    let all = [
        FrontLeft,
        FrontRight,
        Center,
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
        Custom("WideLeft".into()),
        Custom("WideRight".into()),
        Custom("TopSideLeft".into()),
        Custom("TopSideRight".into()),
    ];
    label
        .and_then(|l| {
            all.into_iter()
                .find(|r| role_info(r).is_some_and(|(rl, _)| rl == l))
        })
        .unwrap_or_else(|| Custom(s.id.clone()))
}

/// The on-disk and wire shape of a speaker: the v2 fields, plus the v0.1
/// `role` and Cartesian `position`, which are turned into v2 on reading.
#[derive(Deserialize)]
pub(crate) struct SpeakerRepr {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    kind: Option<SpeakerKind>,
    #[serde(default)]
    azimuth: Option<f32>,
    #[serde(default)]
    elevation: Option<f32>,
    #[serde(default)]
    distance: Option<f32>,
    // v0.1
    #[serde(default)]
    role: Option<SpeakerRole>,
    #[serde(default)]
    position: Option<Position3>,
    #[serde(default = "default_spl")]
    max_spl_db: f32,
    #[serde(default, deserialize_with = "secs")]
    latency: Duration,
}

fn default_spl() -> f32 {
    DEFAULT_MAX_SPL_DB
}

fn secs<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
    let s = f64::deserialize(d)?;
    if s.is_finite() && s >= 0.0 {
        Ok(Duration::from_secs_f64(s))
    } else {
        Err(serde::de::Error::custom(
            "latency must be a positive number",
        ))
    }
}

impl From<SpeakerRepr> for SpeakerDescriptor {
    fn from(r: SpeakerRepr) -> Self {
        let from_role = r.role.as_ref().and_then(role_info);
        let label = r.label.or_else(|| from_role.map(|(l, _)| l.to_string()));
        let parsed = label.as_deref().and_then(Label::parse);
        let kind = r.kind.unwrap_or(
            if r.role == Some(SpeakerRole::Subwoofer) || parsed.is_some_and(Label::is_lfe) {
                SpeakerKind::Subwoofer
            } else {
                SpeakerKind::FullRange
            },
        );
        let (azimuth, elevation, distance) = match (r.azimuth, r.position, parsed) {
            (Some(az), _, _) => (
                az,
                r.elevation.unwrap_or(0.0),
                r.distance.unwrap_or(DEFAULT_DISTANCE_M),
            ),
            (None, Some(p), _) => cartesian_to_spherical(p),
            (None, None, Some(l)) => {
                let (az, el) = l.nominal();
                (
                    az,
                    r.elevation.unwrap_or(el),
                    r.distance.unwrap_or(DEFAULT_DISTANCE_M),
                )
            }
            (None, None, None) => (
                0.0,
                r.elevation.unwrap_or(0.0),
                r.distance.unwrap_or(DEFAULT_DISTANCE_M),
            ),
        };
        let name = r
            .name
            .or_else(|| from_role.map(|(_, n)| n.to_string()))
            .unwrap_or_else(|| r.id.clone());
        SpeakerDescriptor {
            id: r.id,
            name,
            label,
            kind,
            azimuth,
            elevation,
            distance,
            max_spl_db: r.max_spl_db,
            latency: r.latency,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_labels_parse_and_print() {
        for t in [
            "M+030", "M-030", "M+000", "M+180", "U-045", "T+000", "B+045", "LFE1", "LFE4",
        ] {
            assert_eq!(Label::parse(t).unwrap().to_string(), t);
        }
        assert_eq!(Label::parse("m+030").unwrap().to_string(), "M+030");
        for t in [
            "M+30", "M030", "X+030", "T+030", "M+181", "LFE0", "LFE5", "", "M+03a",
        ] {
            assert!(Label::parse(t).is_none(), "{t}");
        }
    }

    #[test]
    fn test_label_sign_is_opposite_to_azimuth() {
        assert_eq!(Label::parse("M+030").unwrap().nominal(), (-30.0, 0.0));
        assert_eq!(Label::parse("U-110").unwrap().nominal(), (110.0, 30.0));
        assert_eq!(Label::parse("T+000").unwrap().nominal().1, 90.0);
    }

    #[test]
    fn test_spherical_round_trip() {
        for (az, el, d) in [(-30.0, 0.0, 2.5), (110.0, 30.0, 1.2), (180.0, -10.0, 3.0)] {
            let (a, e, r) = cartesian_to_spherical(spherical_to_cartesian(az, el, d));
            assert!((wrap_azimuth(a - az)).abs() < 1e-3, "{az} -> {a}");
            assert!((e - el).abs() < 1e-3);
            assert!((r - d).abs() < 1e-4);
        }
    }

    #[test]
    fn test_ids() {
        for ok in [
            "FL",
            "kitchen-left",
            "sub_2",
            "a.b",
            "550e8400-e29b-41d4-a716-446655440000",
        ] {
            assert!(is_valid_id(ok), "{ok}");
        }
        for bad in ["", "-x", "a b", "ä", &"x".repeat(65)] {
            assert!(!is_valid_id(bad), "{bad}");
        }
    }
}
