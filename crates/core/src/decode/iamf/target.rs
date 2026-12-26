// SPDX-License-Identifier: Apache-2.0

//! Which speaker layout libiamf renders a stream to.
//!
//! libiamf renders to standard layouts only; the engine places the result on
//! the actual speakers by position ([`PositionMap`]). So the choice is the
//! layout that leaves that step the least to do: a standard room gets its
//! own, and anything else the nearest.

use audio_ninja_iamf::{ElementType, SoundSystem, StreamInfo};

use crate::layout::{Label, Layer};
use crate::spatial::{PositionMap, Spread, CONTENT_22_2};
use crate::SpeakerDescriptor;

/// Layouts to render to, the first of equals preferred. BS.2051 system G
/// (9.1.4) is left out: two of its speakers have no fixed place.
const SYSTEMS: [SoundSystem; 14] = [
    SoundSystem::Stereo,
    SoundSystem::Mono,
    SoundSystem::Surround5_1,
    SoundSystem::Surround3_1_2,
    SoundSystem::Surround5_1_2,
    SoundSystem::Surround7_1,
    SoundSystem::Surround5_1_4,
    SoundSystem::Surround7_1_2,
    SoundSystem::SoundSystemE,
    SoundSystem::Surround7_1_4,
    SoundSystem::SoundSystemF,
    SoundSystem::Surround9_1_6,
    SoundSystem::Surround7_1_5_4,
    SoundSystem::Surround22_2,
];

/// What each channel libiamf renders for `system` is, in its channel order.
pub(super) fn labels(system: SoundSystem) -> Vec<Label> {
    let names: &[&str] = match system {
        SoundSystem::Mono => &["M+000"],
        SoundSystem::Stereo => &["M+030", "M-030"],
        SoundSystem::Surround3_1_2 => &["M+030", "M-030", "M+000", "LFE1", "U+045", "U-045"],
        SoundSystem::Surround5_1 => &["M+030", "M-030", "M+000", "LFE1", "M+110", "M-110"],
        SoundSystem::Surround5_1_2 => &[
            "M+030", "M-030", "M+000", "LFE1", "M+110", "M-110", "U+030", "U-030",
        ],
        SoundSystem::Surround5_1_4 => &[
            "M+030", "M-030", "M+000", "LFE1", "M+110", "M-110", "U+030", "U-030", "U+110", "U-110",
        ],
        SoundSystem::SoundSystemE => &[
            "M+030", "M-030", "M+000", "LFE1", "M+110", "M-110", "U+030", "U-030", "U+110",
            "U-110", "B+000",
        ],
        SoundSystem::SoundSystemF => &[
            "M+000", "M+030", "M-030", "U+045", "U-045", "M+090", "M-090", "M+135", "M-135",
            "U+180", "LFE1", "LFE2",
        ],
        SoundSystem::Surround7_1 => &[
            "M+030", "M-030", "M+000", "LFE1", "M+090", "M-090", "M+135", "M-135",
        ],
        SoundSystem::Surround7_1_2 => &[
            "M+030", "M-030", "M+000", "LFE1", "M+090", "M-090", "M+135", "M-135", "U+045", "U-045",
        ],
        SoundSystem::Surround7_1_4 => &[
            "M+030", "M-030", "M+000", "LFE1", "M+090", "M-090", "M+135", "M-135", "U+045",
            "U-045", "U+135", "U-135",
        ],
        SoundSystem::Surround9_1_6 => &[
            "M+060", "M-060", "M+000", "LFE1", "M+135", "M-135", "M+030", "M-030", "M+090",
            "M-090", "U+045", "U-045", "U+135", "U-135", "U+090", "U-090",
        ],
        SoundSystem::Surround7_1_5_4 => &[
            "M+030", "M-030", "M+000", "LFE1", "M+090", "M-090", "M+135", "M-135", "U+045",
            "U-045", "T+000", "U+135", "U-135", "B+045", "B-045", "B+135", "B-135",
        ],
        SoundSystem::Surround22_2 => return CONTENT_22_2.to_vec(),
        // Not in `SYSTEMS`.
        SoundSystem::Surround9_1_4 => &[],
    };
    names.iter().filter_map(|n| Label::parse(n)).collect()
}

/// The layout's usual name.
pub(super) fn name(system: SoundSystem) -> &'static str {
    match system {
        SoundSystem::Mono => "mono",
        SoundSystem::Stereo => "stereo",
        SoundSystem::Surround3_1_2 => "3.1.2",
        SoundSystem::Surround5_1 => "5.1",
        SoundSystem::Surround5_1_2 => "5.1.2",
        SoundSystem::Surround5_1_4 => "5.1.4",
        SoundSystem::SoundSystemE => "5.1.4.1",
        SoundSystem::SoundSystemF => "7.2.3",
        SoundSystem::Surround7_1 => "7.1",
        SoundSystem::Surround7_1_2 => "7.1.2",
        SoundSystem::Surround7_1_4 => "7.1.4",
        SoundSystem::Surround9_1_4 => "9.1.4",
        SoundSystem::Surround9_1_6 => "9.1.6",
        SoundSystem::Surround7_1_5_4 => "7.1.5.4",
        SoundSystem::Surround22_2 => "22.2",
    }
}

/// IAMF's `sound_system` value for `system`.
pub(super) fn sound_system(system: SoundSystem) -> u8 {
    SoundSystem::ALL
        .iter()
        .position(|s| *s == system)
        .unwrap_or(0) as u8
}

/// Channels of the layout with this `sound_system` value.
pub(super) fn channels_of(sound_system: u8) -> usize {
    SoundSystem::ALL
        .get(usize::from(sound_system))
        .map_or(0, |s| s.channel_count())
}

/// The elements a layout is chosen for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Content {
    /// Layout of the largest channel bed, or 7.1.4 with ambisonics or
    /// objects.
    pub natural: SoundSystem,
    /// Channel beds only.
    beds_only: bool,
}

impl Content {
    /// The elements in `ids`, or all of them if none is.
    pub fn new(info: &StreamInfo, ids: &[u32]) -> Self {
        let mut elements: Vec<_> = info
            .audio_elements
            .iter()
            .filter(|e| ids.contains(&e.element_id))
            .collect();
        if elements.is_empty() {
            elements = info.audio_elements.iter().collect();
        }
        Self {
            natural: elements
                .iter()
                .map(|e| match e.element_type {
                    ElementType::ChannelBased => bed(e.channel_layout_raw),
                    _ => SoundSystem::Surround7_1_4,
                })
                .max_by_key(|l| l.channel_count())
                .unwrap_or(SoundSystem::Stereo),
            beds_only: elements
                .iter()
                .all(|e| e.element_type == ElementType::ChannelBased),
        }
    }
}

/// The layout of a channel bed, from libiamf's `IAChannelLayoutType`. The
/// partial layouts of the expanded profiles belong to a larger one.
fn bed(layout: i32) -> SoundSystem {
    match layout {
        0 => SoundSystem::Mono,
        1 | 9 => SoundSystem::Stereo, // 9: binaural, played as stereo
        2 => SoundSystem::Surround5_1,
        3 => SoundSystem::Surround5_1_2,
        4 | 0x11 => SoundSystem::Surround5_1_4,
        5 => SoundSystem::Surround7_1,
        6 => SoundSystem::Surround7_1_2,
        8 => SoundSystem::Surround3_1_2,
        0x18..=0x1c => SoundSystem::Surround9_1_6,
        0x1d..=0x1f => SoundSystem::Surround22_2,
        0x20..=0x23 => SoundSystem::Surround7_1_5_4,
        _ => SoundSystem::Surround7_1_4,
    }
}

/// What `system` leaves to be fitted to `room`: 0 when every channel has a
/// speaker of its own and every speaker a channel.
fn misfit(system: SoundSystem, room: &[SpeakerDescriptor]) -> f32 {
    let mains: Vec<Label> = labels(system).into_iter().filter(|l| !l.is_lfe()).collect();
    let map = PositionMap::new(&mains, room, Spread::Front);
    let column = |i: usize| (0..room.len()).map(move |o| (i, o));
    // A speaker no channel is meant for is only reached through others: the
    // sound there is less exact.
    let missed: f32 = room
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_subwoofer())
        .map(|(o, _)| (0..mains.len()).map(|i| map.gain(i, o)).fold(0.0, f32::max))
        .map(|best| 1.0 - best * best)
        .sum();
    // Channels that share speakers add up there: a sound between the two
    // gets louder than it should be.
    let mut shared = 0.0;
    for a in 0..mains.len() {
        for b in 0..a {
            let dot: f32 = column(a)
                .map(|(i, o)| map.gain(i, o) * map.gain(b, o))
                .sum();
            shared += dot * dot;
        }
    }
    4.0 * missed + shared
}

/// Main channels per layer.
fn size(system: SoundSystem) -> [usize; 3] {
    let mut n = [0; 3];
    for l in labels(system) {
        match l {
            Label::Position { layer, .. } => match layer {
                Layer::Middle => n[0] += 1,
                Layer::Upper | Layer::Top => n[1] += 1,
                Layer::Bottom => n[2] += 1,
            },
            Label::Lfe(_) => {}
        }
    }
    n
}

fn has_lfe(system: SoundSystem) -> bool {
    labels(system).iter().any(|l| l.is_lfe())
}

/// The layout to render `content` to for `room` (empty: unknown, or
/// headphones, which take the stream as it is).
pub(super) fn choose(content: Content, room: &[SpeakerDescriptor]) -> SoundSystem {
    if room.iter().all(|s| s.is_subwoofer()) {
        return content.natural;
    }
    // Rendering to a layout without an LFE channel drops the LFE.
    let subs = room.iter().any(|s| s.is_subwoofer());
    let loses_lfe = |s: SoundSystem| subs && has_lfe(content.natural) && !has_lfe(s);
    let cost = |s: SoundSystem| misfit(s, room) + if loses_lfe(s) { 8.0 } else { 0.0 };
    let mut best = (content.natural, f32::MAX);
    for system in SYSTEMS {
        let cost = cost(system);
        if cost < best.1 {
            best = (system, cost);
        }
    }
    if !content.beds_only {
        return best.0;
    }
    // A bed is fitted as it was made, with one exception: a smaller standard
    // room gets the downmix the stream describes for it.
    let (full, target) = (size(content.natural), size(best.0));
    let smaller = target.iter().zip(full).all(|(t, f)| *t <= f);
    if best.1 < 1e-6 && smaller {
        best.0
    } else {
        content.natural
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::layout_from_name;

    fn room(name: &str) -> Vec<SpeakerDescriptor> {
        layout_from_name(name).expect(name).speakers
    }

    const OBJECTS: Content = Content {
        natural: SoundSystem::Surround7_1_4,
        beds_only: false,
    };

    fn bed_of(natural: SoundSystem) -> Content {
        Content {
            natural,
            beds_only: true,
        }
    }

    #[test]
    fn every_layout_names_all_its_channels() {
        for system in SYSTEMS {
            assert_eq!(labels(system).len(), system.channel_count(), "{system:?}");
        }
    }

    #[test]
    fn standard_rooms_get_their_own_layout() {
        for (name, system) in [
            ("mono", SoundSystem::Mono),
            ("2.0", SoundSystem::Stereo),
            ("3.1.2", SoundSystem::Surround3_1_2),
            ("5.1", SoundSystem::Surround5_1),
            ("5.1.2", SoundSystem::Surround5_1_2),
            ("5.1.4", SoundSystem::Surround5_1_4),
            ("7.1", SoundSystem::Surround7_1),
            ("7.1.2", SoundSystem::Surround7_1_2),
            ("7.1.4", SoundSystem::Surround7_1_4),
            ("9.1.6", SoundSystem::Surround9_1_6),
            ("22.2", SoundSystem::Surround22_2),
        ] {
            assert!(misfit(system, &room(name)) < 1e-6, "{name}");
            assert_eq!(choose(OBJECTS, &room(name)), system, "{name}");
        }
    }

    #[test]
    fn other_rooms_get_the_nearest() {
        // Four corners: nothing sits at the sides or in the centre.
        assert_eq!(choose(OBJECTS, &room("quad")), SoundSystem::Surround5_1);
        // Two speakers with a subwoofer, as long as the subwoofer has
        // something to play.
        let objects_only = Content {
            natural: SoundSystem::Stereo,
            ..OBJECTS
        };
        assert_eq!(choose(objects_only, &room("2.1")), SoundSystem::Stereo);
        // A 5.1 room whose surrounds stand a bit off.
        let mut off = room("5.1");
        for s in &mut off {
            if s.azimuth.abs() > 100.0 {
                s.azimuth += 6.0;
                s.label = None;
            }
        }
        assert_eq!(choose(OBJECTS, &off), SoundSystem::Surround5_1);
    }

    #[test]
    fn beds_are_downmixed_for_a_standard_room_and_never_blown_up() {
        let bed = bed_of(SoundSystem::Surround7_1_4);
        assert_eq!(choose(bed, &room("2.0")), SoundSystem::Stereo);
        assert_eq!(choose(bed, &room("5.1")), SoundSystem::Surround5_1);
        assert_eq!(choose(bed, &room("7.1.4")), SoundSystem::Surround7_1_4);
        // Not a standard room, or one with more speakers: as it was made.
        assert_eq!(choose(bed, &room("quad")), SoundSystem::Surround7_1_4);
        let stereo = bed_of(SoundSystem::Stereo);
        assert_eq!(choose(stereo, &room("7.1.4")), SoundSystem::Stereo);
        let five = bed_of(SoundSystem::Surround5_1);
        assert_eq!(choose(five, &room("5.1.2")), SoundSystem::Surround5_1);
        // The subwoofer of a 2.1 room keeps its channel.
        assert_eq!(choose(five, &room("2.1")), SoundSystem::Surround5_1);
        // Nothing known about the speakers.
        assert_eq!(choose(five, &[]), SoundSystem::Surround5_1);
    }
}
