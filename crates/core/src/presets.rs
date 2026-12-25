// SPDX-License-Identifier: Apache-2.0

//! The preset speaker layouts, read from `presets/layouts.toml`.
//!
//! Each preset has an id that never changes, maybe aliases (`2.0` for
//! `stereo`, or its BS.2051 name like `4+5+0`), and the groups a picker shows
//! it in. [`layout_from_name`] turns one into a [`SpeakerLayout`].

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::layout::{Label, DEFAULT_DISTANCE_M, DEFAULT_MAX_SPL_DB};
use crate::{SpeakerDescriptor, SpeakerKind, SpeakerLayout};

/// Maximum SPL a preset's subwoofers get.
const SUB_MAX_SPL_DB: f32 = 120.0;

/// A heading in the preset list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetGroup {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// A ready-made layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// Never changes: saved layouts refer to it.
    pub id: String,
    /// What a picker shows.
    pub name: String,
    /// Other names [`layout_from_name`] takes for it.
    pub aliases: Vec<String>,
    /// Ids of the groups it is in; at least one.
    pub groups: Vec<String>,
    /// Where its angles come from.
    pub source: String,
    pub speakers: Vec<SpeakerDescriptor>,
}

/// Every preset, in the order a picker shows them, and their groups.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetLibrary {
    pub groups: Vec<PresetGroup>,
    pub presets: Vec<Preset>,
}

impl PresetLibrary {
    /// The preset with this id or alias.
    pub fn find(&self, name: &str) -> Option<&Preset> {
        self.presets
            .iter()
            .find(|p| p.id == name || p.aliases.iter().any(|a| a == name))
    }

    /// The presets in one group.
    pub fn in_group<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a Preset> {
        self.presets
            .iter()
            .filter(move |p| p.groups.iter().any(|g| g == group))
    }
}

/// The presets that ship with the app.
pub fn library() -> &'static PresetLibrary {
    static LIBRARY: LazyLock<PresetLibrary> = LazyLock::new(|| {
        parse(include_str!("../presets/layouts.toml"))
            .unwrap_or_else(|e| panic!("presets/layouts.toml: {e}"))
    });
    &LIBRARY
}

/// Every name [`layout_from_name`] knows, aliases included.
pub fn preset_names() -> impl Iterator<Item = &'static str> {
    library()
        .presets
        .iter()
        .flat_map(|p| std::iter::once(&p.id).chain(&p.aliases))
        .map(String::as_str)
}

/// The layout a preset id or alias stands for. The layout is called what was
/// asked for and records it in `based_on`.
pub fn layout_from_name(name: &str) -> Option<SpeakerLayout> {
    let preset = library().find(name)?;
    Some(SpeakerLayout {
        name: name.into(),
        based_on: Some(name.into()),
        speakers: preset.speakers.clone(),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    names: HashMap<String, String>,
    groups: Vec<PresetGroup>,
    presets: Vec<PresetEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetEntry {
    id: String,
    name: String,
    #[serde(default)]
    aliases: Vec<String>,
    groups: Vec<String>,
    source: String,
    speakers: Vec<SpeakerEntry>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SpeakerEntry {
    /// `"<id> <label>"`
    Short(String),
    Full(FullSpeaker),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FullSpeaker {
    id: String,
    label: String,
    name: Option<String>,
    elevation: Option<f32>,
}

/// Read a preset file and check it: names are unique, groups exist, and every
/// layout is valid.
fn parse(text: &str) -> Result<PresetLibrary, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut taken = HashSet::new();
    let mut presets = Vec::new();
    for entry in file.presets {
        let id = &entry.id;
        for name in std::iter::once(id).chain(&entry.aliases) {
            if !taken.insert(name.clone()) {
                return Err(format!("{name:?} names two presets"));
            }
        }
        if entry.groups.is_empty() {
            return Err(format!("{id} is in no group"));
        }
        if let Some(g) = entry
            .groups
            .iter()
            .find(|g| file.groups.iter().all(|known| known.id != **g))
        {
            return Err(format!("{id}: no group {g:?}"));
        }
        let speakers = entry
            .speakers
            .iter()
            .map(|s| speaker(s, &file.names).map_err(|e| format!("{id}: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        let layout = SpeakerLayout {
            name: entry.name,
            based_on: None,
            speakers,
        };
        layout.validate().map_err(|e| format!("{id}: {e}"))?;
        presets.push(Preset {
            id: entry.id,
            name: layout.name,
            aliases: entry.aliases,
            groups: entry.groups,
            source: entry.source,
            speakers: layout.speakers,
        });
    }
    Ok(PresetLibrary {
        groups: file.groups,
        presets,
    })
}

fn speaker(
    entry: &SpeakerEntry,
    names: &HashMap<String, String>,
) -> Result<SpeakerDescriptor, String> {
    let (id, label, name, elevation) = match entry {
        SpeakerEntry::Short(text) => {
            let (id, label) = text
                .split_once(' ')
                .ok_or_else(|| format!("{text:?} is not \"<id> <label>\""))?;
            (id, label, None, None)
        }
        SpeakerEntry::Full(s) => (
            s.id.as_str(),
            s.label.as_str(),
            s.name.as_ref(),
            s.elevation,
        ),
    };
    let parsed = Label::parse(label).ok_or_else(|| format!("{label:?} is not a label"))?;
    let name = name
        .or_else(|| names.get(id))
        .ok_or_else(|| format!("no name for speaker {id}"))?;
    let (azimuth, nominal_elevation) = parsed.nominal();
    let sub = parsed.is_lfe();
    Ok(SpeakerDescriptor {
        id: id.into(),
        name: name.clone(),
        label: Some(parsed.to_string()),
        kind: if sub {
            SpeakerKind::Subwoofer
        } else {
            SpeakerKind::FullRange
        },
        azimuth,
        elevation: elevation.unwrap_or(nominal_elevation),
        distance: DEFAULT_DISTANCE_M,
        max_spl_db: if sub {
            SUB_MAX_SPL_DB
        } else {
            DEFAULT_MAX_SPL_DB
        },
        latency: Duration::ZERO,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(preset: &str) -> String {
        format!(
            "[names]\nFL = \"Front left\"\n\
             [[groups]]\nid = \"g\"\nname = \"G\"\ndescription = \"\"\n\
             [[presets]]\nid = \"a\"\nname = \"A\"\nsource = \"\"\n{preset}"
        )
    }

    #[test]
    fn test_reads_both_speaker_shapes() {
        let lib = parse(&file(
            "groups = [\"g\"]\nspeakers = [\"FL M+030\", \
             { id = \"X\", label = \"U+180\", name = \"Back\", elevation = 45 }]",
        ))
        .unwrap();
        let s = &lib.presets[0].speakers;
        assert_eq!((s[0].name.as_str(), s[0].azimuth), ("Front left", -30.0));
        assert_eq!((s[1].name.as_str(), s[1].elevation), ("Back", 45.0));
        assert_eq!(s[1].azimuth.abs(), 180.0);
    }

    #[test]
    fn test_mistakes_are_named() {
        for (preset, says) in [
            ("groups = [\"h\"]\nspeakers = [\"FL M+030\"]", "no group"),
            ("groups = []\nspeakers = [\"FL M+030\"]", "no group"),
            ("groups = [\"g\"]\nspeakers = [\"FL\"]", "<label>"),
            ("groups = [\"g\"]\nspeakers = [\"FL M30\"]", "not a label"),
            ("groups = [\"g\"]\nspeakers = [\"XX M+030\"]", "no name"),
            ("groups = [\"g\"]\nspeakers = []", "at least one"),
            (
                "groups = [\"g\"]\nspeakers = [\"FL M+030\", \"FL M-030\"]",
                "used twice",
            ),
            (
                "groups = [\"g\"]\naliases = [\"a\"]\nspeakers = [\"FL M+030\"]",
                "two presets",
            ),
        ] {
            let e = parse(&file(preset)).unwrap_err();
            assert!(e.contains(says), "{preset}: {e}");
        }
    }
}
