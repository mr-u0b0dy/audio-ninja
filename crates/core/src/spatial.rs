// SPDX-License-Identifier: Apache-2.0

//! Rendering content by position: each content channel is a virtual speaker
//! at its standard ITU-R BS.2051 position, placed onto whatever speakers the
//! room has.
//!
//! [`PositionMap::new`] turns the content's channel labels and the room into
//! a gain matrix:
//!
//! - a speaker with the channel's label, or close enough to its position,
//!   plays the channel unchanged;
//! - otherwise the channel is panned between its two neighbours in the same
//!   height layer (pairwise VBAP); where no pair spans it, as behind a stereo
//!   pair, the nearer speaker takes it;
//! - a height layer the room lacks folds to ear level at the same azimuth.
//!
//! Every main channel keeps its energy (the squares of its gains sum to 1).
//! LFE channels go to the subwoofers as they are ([`lfe_gains`]); their gain,
//! the crossovers and rooms without a subwoofer are bass management's
//! ([`crate::bass`]), which works on what the map puts out.

use serde::{Deserialize, Serialize};

use crate::layout::{wrap_azimuth, Label, Layer};
use crate::{AudioBlock, SpeakerDescriptor};

/// How stereo and mono content uses the speakers beyond the front pair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    /// Front speakers only.
    #[default]
    Front,
    /// Every main speaker plays its side of the stereo signal: surrounds
    /// quieter than the fronts, heights quieter still, same total energy.
    Fill,
}

/// A channel this close to a speaker (degrees of azimuth, ear level) is
/// played by it alone.
const NEAR_DEG: f32 = 15.0;
/// The same for the height layers, which hearing places less exactly and
/// layouts place less consistently (±30 to ±45, ±110 to ±135).
const NEAR_HEIGHT_DEG: f32 = 30.0;
/// ... unless the next speaker is less than this many times further away:
/// then the channel sits between the two and is panned.
const NEAR_RATIO: f32 = 2.5;
/// The main left and right go to one speaker on their side up to this far
/// off centre, so a wide or narrow front pair keeps its separation.
const FRONT_MAX_DEG: f32 = 75.0;
const FRONT_MIN_DEG: f32 = 5.0;
/// Widest gap a pair of speakers can pan across.
const MAX_PAIR_GAP_DEG: f32 = 160.0;
/// Across a wider gap, a channel whose distances to both edges differ by
/// less than this is shared by the two.
const SHARE_DEG: f32 = 20.0;
/// A height channel further than this from the layer's nearest speaker is
/// played at ear level instead. Rear heights (±135°) still reach front
/// heights above the fronts (±30°).
const HEIGHT_REACH_DEG: f32 = 110.0;

/// Fill: level of the surrounds and of the heights below the fronts.
const FILL_SURROUND: f32 = std::f32::consts::FRAC_1_SQRT_2;
const FILL_HEIGHT: f32 = 0.5;

const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

const fn mid(angle: i32) -> Label {
    Label::Position {
        layer: Layer::Middle,
        angle,
    }
}

const fn up(angle: i32) -> Label {
    Label::Position {
        layer: Layer::Upper,
        angle,
    }
}

const fn low(angle: i32) -> Label {
    Label::Position {
        layer: Layer::Bottom,
        angle,
    }
}

const TOP: Label = Label::Position {
    layer: Layer::Top,
    angle: 0,
};

/// 22.2 (BS.2051 sound system H, 9+10+3) in its standard channel order.
pub const CONTENT_22_2: [Label; 24] = [
    mid(60),
    mid(-60),
    mid(0),
    Label::Lfe(1),
    mid(135),
    mid(-135),
    mid(30),
    mid(-30),
    mid(180),
    Label::Lfe(2),
    mid(90),
    mid(-90),
    up(45),
    up(-45),
    up(0),
    TOP,
    up(135),
    up(-135),
    up(90),
    up(-90),
    up(180),
    low(0),
    low(45),
    low(-45),
];

/// The usual meaning of `count` channels that say nothing about themselves,
/// in WAVE order (5.1 is L R C LFE Ls Rs, 7.1 is L R C LFE Lb Rb Ls Rs);
/// 24 channels are 22.2 in BS.2051 order. `None` for counts without a usual
/// meaning.
pub fn labels_for_count(count: usize) -> Option<Vec<Label>> {
    let lr = [mid(30), mid(-30)];
    let bed = |rest: &[Label]| [&lr[..], &[mid(0), Label::Lfe(1)], rest].concat();
    let tops = [up(45), up(-45), up(135), up(-135)];
    let seven = [mid(135), mid(-135), mid(90), mid(-90)];
    Some(match count {
        1 => vec![mid(0)],
        2 => lr.to_vec(),
        3 => vec![lr[0], lr[1], mid(0)],
        4 => vec![lr[0], lr[1], mid(135), mid(-135)],
        5 => vec![lr[0], lr[1], mid(0), mid(110), mid(-110)],
        6 => bed(&[mid(110), mid(-110)]),
        7 => bed(&[mid(180), mid(110), mid(-110)]),
        8 => bed(&seven),
        10 => bed(&[&[mid(110), mid(-110)], &tops[..]].concat()),
        12 => bed(&[seven, tops].concat()),
        24 => CONTENT_22_2.to_vec(),
        _ => return None,
    })
}

/// The speakers a sink with `channels` channels is taken to have when no
/// layout says so, in channel order; `None` for counts without a usual
/// meaning (most are audio interfaces, whose channels are just numbers).
pub fn speakers_for_count(channels: usize) -> Option<Vec<SpeakerDescriptor>> {
    if channels > 8 {
        return None;
    }
    Some(
        labels_for_count(channels)?
            .into_iter()
            .map(speaker_at)
            .collect(),
    )
}

/// The channel each of `room`'s speakers plays on when a sink with
/// `channels` channels is used without routes; `None` past the sink's last.
///
/// Speakers the sink is known to have ([`speakers_for_count`]) go to their
/// own channel: a 7.1 device has its backs before its sides, whatever order
/// the layout lists them in. If any speaker is not one of those, all go in
/// layout order.
pub fn auto_channels(room: &[SpeakerDescriptor], channels: usize) -> Vec<Option<usize>> {
    let known: Vec<String> = speakers_for_count(channels)
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.id)
        .collect();
    let own: Option<Vec<Option<usize>>> = room
        .iter()
        .map(|s| {
            let label = s.label.as_deref().and_then(Label::parse)?.to_string();
            known.iter().position(|k| *k == label).map(Some)
        })
        .collect();
    own.unwrap_or_else(|| {
        (0..room.len())
            .map(|i| (i < channels).then_some(i))
            .collect()
    })
}

/// A speaker standing exactly where `label` says.
pub fn speaker_at(label: Label) -> SpeakerDescriptor {
    let (azimuth, elevation) = label.nominal();
    let mut s = SpeakerDescriptor::new(
        label.to_string(),
        azimuth,
        elevation,
        crate::layout::DEFAULT_DISTANCE_M,
    );
    s.label = Some(label.to_string());
    if label.is_lfe() {
        s.kind = crate::SpeakerKind::Subwoofer;
    }
    s
}

/// The room's own speakers as content: what each one plays, as a label
/// (its own, or its position rounded to a degree).
pub fn room_labels(room: &[SpeakerDescriptor]) -> Vec<Label> {
    let mains = mains(room);
    room.iter()
        .enumerate()
        .map(|(i, s)| {
            let own = s.label.as_deref().and_then(Label::parse);
            match (own, mains.iter().find(|m| m.index == i)) {
                (Some(l), _) => l,
                (None, Some(m)) if m.layer == Layer::Top => TOP,
                (None, Some(m)) => Label::Position {
                    layer: m.layer,
                    angle: -(m.azimuth.round() as i32),
                },
                (None, None) => Label::Lfe(1),
            }
        })
        .collect()
}

/// Where a content channel ends up: `(speaker index, gain)`.
type Gains = Vec<(usize, f32)>;

/// A full-range speaker as the panner sees it.
struct Main {
    index: usize,
    label: Option<Label>,
    layer: Layer,
    azimuth: f32,
}

fn mains(room: &[SpeakerDescriptor]) -> Vec<Main> {
    room.iter()
        .enumerate()
        .filter(|(_, s)| !s.is_subwoofer())
        .map(|(index, s)| {
            let label = s.label.as_deref().and_then(Label::parse);
            let layer = match label {
                Some(Label::Position { layer, .. }) => layer,
                _ if s.elevation > 75.0 => Layer::Top,
                _ if s.elevation >= 15.0 => Layer::Upper,
                _ if s.elevation <= -15.0 => Layer::Bottom,
                _ => Layer::Middle,
            };
            Main {
                index,
                label,
                layer,
                azimuth: wrap_azimuth(s.azimuth),
            }
        })
        .collect()
}

fn away(a: f32, b: f32) -> f32 {
    wrap_azimuth(a - b).abs()
}

/// Equal shares of one channel's energy.
fn shared(speakers: &[&Main]) -> Gains {
    let g = 1.0 / (speakers.len().max(1) as f32).sqrt();
    speakers.iter().map(|s| (s.index, g)).collect()
}

/// Pan a main (not LFE) content channel onto the room's full-range speakers.
/// Empty only when there are none. The squares of the gains sum to 1.
pub fn pan_gains(channel: Label, room: &[SpeakerDescriptor]) -> Vec<(usize, f32)> {
    pan(channel, &mains(room))
}

fn pan(channel: Label, room: &[Main]) -> Gains {
    let Label::Position { layer, .. } = channel else {
        return Vec::new();
    };
    if let Some(s) = room.iter().find(|s| s.label == Some(channel)) {
        return vec![(s.index, 1.0)];
    }
    let order = match layer {
        Layer::Middle => [Layer::Middle, Layer::Upper, Layer::Bottom, Layer::Top],
        Layer::Upper => [Layer::Upper, Layer::Middle, Layer::Top, Layer::Bottom],
        Layer::Bottom => [Layer::Bottom, Layer::Middle, Layer::Upper, Layer::Top],
        Layer::Top => [Layer::Top, Layer::Upper, Layer::Middle, Layer::Bottom],
    };
    let azimuth = channel.nominal().0;
    let layers: Vec<(Layer, Vec<&Main>)> = order
        .into_iter()
        .map(|l| (l, room.iter().filter(|s| s.layer == l).collect::<Vec<_>>()))
        .filter(|(_, speakers)| !speakers.is_empty())
        .collect();
    let Some((first, speakers)) = layers.first() else {
        return Vec::new();
    };
    // Straight above has no azimuth: everything around it shares it.
    if layer == Layer::Top || *first == Layer::Top {
        return shared(speakers);
    }
    // A height layer with nothing near this azimuth (two front heights, a
    // rear height channel) is worse than the right azimuth at ear level.
    let nearest = speakers
        .iter()
        .map(|s| away(s.azimuth, azimuth))
        .fold(f32::MAX, f32::min);
    if *first != Layer::Middle && nearest > HEIGHT_REACH_DEG {
        if let Some((_, ear)) = layers.iter().find(|(l, _)| *l == Layer::Middle) {
            return pan_ring(azimuth, ear, NEAR_DEG);
        }
    }
    if channel == mid(30) || channel == mid(-30) {
        let side = azimuth.signum();
        let front = speakers
            .iter()
            .filter(|s| (FRONT_MIN_DEG..=FRONT_MAX_DEG).contains(&(s.azimuth * side)))
            .min_by(|a, b| away(a.azimuth, azimuth).total_cmp(&away(b.azimuth, azimuth)));
        if let Some(s) = front {
            return vec![(s.index, 1.0)];
        }
    }
    let near = if *first == Layer::Middle {
        NEAR_DEG
    } else {
        NEAR_HEIGHT_DEG
    };
    pan_ring(azimuth, speakers, near)
}

/// Place `azimuth` on the speakers of one layer.
fn pan_ring(azimuth: f32, speakers: &[&Main], near: f32) -> Gains {
    let mut by_distance: Vec<(f32, &Main)> = speakers
        .iter()
        .map(|s| (away(s.azimuth, azimuth), *s))
        .collect();
    by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (d, nearest) = by_distance[0];
    match by_distance.get(1) {
        None => return vec![(nearest.index, 1.0)],
        Some((next, _)) if d < 1e-3 || (d <= near + 1e-3 && *next > d * NEAR_RATIO) => {
            return vec![(nearest.index, 1.0)]
        }
        _ => {}
    }

    // The neighbours on either side, as distances clockwise and
    // anticlockwise from the channel.
    let clockwise = |s: &Main| wrap_azimuth(s.azimuth - azimuth).rem_euclid(360.0);
    let right = speakers
        .iter()
        .min_by(|a, b| clockwise(a).total_cmp(&clockwise(b)));
    let left = speakers
        .iter()
        .max_by(|a, b| clockwise(a).total_cmp(&clockwise(b)));
    let (Some(right), Some(left)) = (right, left) else {
        return Vec::new();
    };
    let (dr, dl) = (clockwise(right), 360.0 - clockwise(left));
    if dr + dl > MAX_PAIR_GAP_DEG {
        return if (dr - dl).abs() < SHARE_DEG {
            shared(&[*left, *right])
        } else {
            vec![(nearest.index, 1.0)]
        };
    }
    // Two-dimensional VBAP, normalized to constant energy.
    let (gl, gr) = (dr.to_radians().sin(), dl.to_radians().sin());
    let norm = gl.hypot(gr);
    vec![(left.index, gl / norm), (right.index, gr / norm)]
}

/// Which subwoofers play LFE channel `channel` of content that has `lfes`
/// LFE channels.
///
/// A single LFE plays on every subwoofer, `1/n` each: the same signal from
/// all of them adds up in amplitude. One of several goes to the subwoofer
/// with its label (or, without one, to all of them). There are no gains for a
/// room without a subwoofer. [`crate::bass`] applies the LFE gain and finds
/// the bass a place there.
pub fn lfe_gains(channel: Label, lfes: usize, room: &[SpeakerDescriptor]) -> Vec<(usize, f32)> {
    let subs: Vec<(usize, Option<Label>)> = room
        .iter()
        .enumerate()
        .filter(|(_, s)| s.is_subwoofer())
        .map(|(i, s)| (i, s.label.as_deref().and_then(Label::parse)))
        .collect();
    if lfes > 1 {
        if let Some((i, _)) = subs.iter().find(|(_, l)| *l == Some(channel)) {
            return vec![(*i, 1.0)];
        }
    }
    let g = 1.0 / subs.len().max(1) as f32;
    subs.into_iter().map(|(i, _)| (i, g)).collect()
}

/// [`Spread::Fill`]: the gains of the left and right channel.
fn fill(room: &[Main]) -> [Gains; 2] {
    let level = |s: &Main| match s.layer {
        Layer::Middle if s.azimuth.abs() <= FRONT_MAX_DEG => 1.0,
        Layer::Middle => FILL_SURROUND,
        _ => FILL_HEIGHT,
    };
    [-1.0f32, 1.0].map(|side| {
        let gains: Gains = room
            .iter()
            .filter_map(|s| {
                let a = s.azimuth.abs();
                let middle = a < FRONT_MIN_DEG || a > 180.0 - FRONT_MIN_DEG;
                if s.layer == Layer::Top || middle {
                    Some((s.index, level(s) * HALF))
                } else if s.azimuth * side > 0.0 {
                    Some((s.index, level(s)))
                } else {
                    None
                }
            })
            .collect();
        normalized(gains)
    })
}

fn normalized(mut gains: Gains) -> Gains {
    let energy: f32 = gains.iter().map(|(_, g)| g * g).sum();
    if energy > 0.0 {
        for (_, g) in &mut gains {
            *g /= energy.sqrt();
        }
    }
    gains
}

/// A gain matrix from content channels to output channels.
#[derive(Clone, Debug, PartialEq)]
pub struct PositionMap {
    inputs: usize,
    /// Per output: `(input, gain)`, gains never 0.
    rows: Vec<Vec<(usize, f32)>>,
}

impl PositionMap {
    /// Place `content` (one label per channel) onto `room` (one output per
    /// speaker, in room order).
    pub fn new(content: &[Label], room: &[SpeakerDescriptor], spread: Spread) -> Self {
        let speakers = mains(room);
        let lfes = content.iter().filter(|l| l.is_lfe()).count();
        let stereo = content == [mid(30), mid(-30)];
        let mono = content == [mid(0)];
        let mut columns: Vec<Gains> = if spread == Spread::Fill && (stereo || mono) {
            let [left, right] = fill(&speakers);
            if stereo {
                vec![left, right]
            } else {
                // The same signal in both channels.
                let mut both: Gains = Vec::new();
                for (i, g) in left.into_iter().chain(right) {
                    match both.iter_mut().find(|(j, _)| *j == i) {
                        Some((_, sum)) => *sum += g,
                        None => both.push((i, g)),
                    }
                }
                vec![normalized(both)]
            }
        } else {
            content
                .iter()
                .map(|&l| match l {
                    Label::Lfe(_) => lfe_gains(l, lfes, room),
                    _ => pan(l, &speakers),
                })
                .collect()
        };
        // One speaker for everything: left and right are mostly the same
        // signal, which would add up to twice its level.
        if speakers.len() == 1 && content.len() > 1 {
            for (column, l) in columns.iter_mut().zip(content) {
                if *l != mid(0) && !l.is_lfe() {
                    column.iter_mut().for_each(|(_, g)| *g *= HALF);
                }
            }
        }
        Self::from_columns(&columns, room.len())
    }

    /// Content whose channels have no known position: channel `i` on output
    /// `i`, the rest dropped or silent.
    pub fn by_index(inputs: usize, outputs: usize) -> Self {
        let columns: Vec<Gains> = (0..inputs)
            .map(|i| if i < outputs { vec![(i, 1.0)] } else { vec![] })
            .collect();
        Self::from_columns(&columns, outputs)
    }

    /// Place `inputs` content channels labelled `content` (empty: unknown)
    /// onto the channels of a sink no layout describes.
    pub fn for_sink(content: &[Label], inputs: usize, channels: usize, spread: Spread) -> Self {
        if content.len() != inputs {
            return Self::by_index(inputs, channels);
        }
        if let Some(room) = speakers_for_count(channels) {
            return Self::new(content, &room, spread);
        }
        // An audio interface: channel numbers, not positions, as long as
        // everything fits.
        if inputs <= channels {
            return Self::by_index(inputs, channels);
        }
        let mut map = (1..channels)
            .rev()
            .find_map(speakers_for_count)
            .map(|room| Self::new(content, &room, spread))
            .unwrap_or_else(|| Self::by_index(inputs, channels));
        map.rows.resize(channels, Vec::new());
        map
    }

    /// Place `inputs` content channels labelled `content` (empty: unknown)
    /// onto a room.
    pub fn for_room(
        content: &[Label],
        inputs: usize,
        room: &[SpeakerDescriptor],
        spread: Spread,
    ) -> Self {
        if content.len() == inputs {
            Self::new(content, room, spread)
        } else {
            Self::by_index(inputs, room.len())
        }
    }

    /// Each input at full level on the output it is wired to, if any.
    pub fn wiring(wires: &[Option<usize>], outputs: usize) -> Self {
        let columns: Vec<Gains> = wires
            .iter()
            .map(|w| w.iter().map(|&o| (o, 1.0)).collect())
            .collect();
        Self::from_columns(&columns, outputs)
    }

    /// The same map with output `i` moved to `wires[i]` of `outputs`.
    pub fn rewired(mut self, wires: &[usize], outputs: usize) -> Self {
        let mut rows = vec![Vec::new(); outputs];
        for (row, &to) in self.rows.drain(..).zip(wires) {
            if let Some(slot) = rows.get_mut(to) {
                *slot = row;
            }
        }
        self.rows = rows;
        self
    }

    /// The same map with `input` also played at full level on `output`, where
    /// it was not heard before.
    pub fn with_direct(mut self, input: usize, output: usize) -> Self {
        self.inputs = self.inputs.max(input + 1);
        self.rows[output].push((input, 1.0));
        self
    }

    /// Another seat than the one the room was made for: a bed of `channels`
    /// channels, in which speaker `i` of `room` has channel `wires[i]`, onto
    /// the same speakers as they are `seen` from there.
    ///
    /// Each surround and height channel is panned within its layer to where
    /// its speaker stood around the main seat. The front speakers, overhead
    /// ones and all other channels keep what they have.
    pub fn for_seat(
        room: &[SpeakerDescriptor],
        seen: &[SpeakerDescriptor],
        wires: &[usize],
        channels: usize,
    ) -> Self {
        let mut columns: Vec<Gains> = (0..channels).map(|c| vec![(c, 1.0)]).collect();
        let before = mains(room);
        let after: Vec<Main> = before
            .iter()
            .map(|m| Main {
                index: m.index,
                label: None,
                layer: m.layer,
                azimuth: wrap_azimuth(seen[m.index].azimuth),
            })
            .collect();
        for m in &before {
            let front = m.layer == Layer::Middle && m.azimuth.abs() <= FRONT_MAX_DEG;
            if front || m.layer == Layer::Top {
                continue;
            }
            let layer: Vec<&Main> = after.iter().filter(|s| s.layer == m.layer).collect();
            let near = if m.layer == Layer::Middle {
                NEAR_DEG
            } else {
                NEAR_HEIGHT_DEG
            };
            if let Some(column) = columns.get_mut(wires[m.index]) {
                *column = pan_ring(m.azimuth, &layer, near)
                    .into_iter()
                    .map(|(i, g)| (wires[i], g))
                    .collect();
            }
        }
        Self::from_columns(&columns, channels)
    }

    fn from_columns(columns: &[Gains], outputs: usize) -> Self {
        let mut rows = vec![Vec::new(); outputs];
        for (input, column) in columns.iter().enumerate() {
            for &(output, g) in column {
                if g != 0.0 {
                    rows[output].push((input, g));
                }
            }
        }
        Self {
            inputs: columns.len(),
            rows,
        }
    }

    pub fn inputs(&self) -> usize {
        self.inputs
    }

    pub fn outputs(&self) -> usize {
        self.rows.len()
    }

    /// The gain from `input` to `output`.
    pub fn gain(&self, input: usize, output: usize) -> f32 {
        self.rows
            .get(output)
            .into_iter()
            .flatten()
            .filter(|(i, _)| *i == input)
            .map(|(_, g)| g)
            .sum()
    }

    /// Every channel stays where it is, unchanged.
    pub fn is_identity(&self) -> bool {
        self.inputs == self.rows.len()
            && self
                .rows
                .iter()
                .enumerate()
                .all(|(o, r)| r.as_slice() == [(o, 1.0)])
    }

    /// Mix `input` into `out`: one channel per output, as long as `input`.
    /// Channels beyond [`Self::inputs`] are ignored, missing ones silent.
    /// Allocation-free once `out` has been sized.
    pub fn process(&self, input: &AudioBlock, out: &mut AudioBlock) {
        self.start(input, out);
        for (row, dst) in self.rows.iter().zip(&mut out.channels) {
            for &(i, g) in row {
                let Some(src) = input.channels.get(i) else {
                    continue;
                };
                for (d, &x) in dst.iter_mut().zip(src) {
                    *d += g * x;
                }
            }
        }
    }

    /// Like [`Self::process`], gliding from `from`'s gains to this map's
    /// over the block, so a change does not click.
    pub fn process_from(&self, from: &PositionMap, input: &AudioBlock, out: &mut AudioBlock) {
        self.start(input, out);
        let step = 1.0 / input.frame_len().max(1) as f32;
        let ends = [(from, 1.0f32, -step), (self, 0.0, step)];
        for (map, start, slope) in ends {
            for (row, dst) in map.rows.iter().zip(&mut out.channels) {
                for &(i, g) in row {
                    let Some(src) = input.channels.get(i) else {
                        continue;
                    };
                    for (n, (d, &x)) in dst.iter_mut().zip(src).enumerate() {
                        *d += g * (start + slope * (n + 1) as f32) * x;
                    }
                }
            }
        }
    }

    fn start(&self, input: &AudioBlock, out: &mut AudioBlock) {
        let frames = input.frame_len();
        out.sample_rate = input.sample_rate;
        out.channels.resize_with(self.rows.len(), Vec::new);
        for ch in &mut out.channels {
            ch.clear();
            ch.resize(frames, 0.0);
        }
    }
}
