// SPDX-License-Identifier: Apache-2.0

//! Sitting somewhere else: the sound of the room's speakers, centred on a
//! seat other than the main one.
//!
//! The layout gives every speaker's place from the main seat, and so does a
//! calibration its delays, levels and corrections. All of that stays. A
//! [`SeatPlan`] holds only what is *different* at the other seat:
//!
//! - **Delay**: a speaker that is now closer waits for the one that came
//!   furthest away, so that all arrive together as they do at the main seat.
//! - **Level**: a speaker that is now closer plays quieter, by 6 dB for half
//!   the distance. Nothing gets louder than it was, so nothing clips; the
//!   speakers as a whole may be a little quieter. Subwoofers keep their level
//!   next to the others: in a room, bass does not fall off with distance.
//! - **Direction**: surround and height speakers stand elsewhere around the
//!   listener, so their channels are panned anew ([`PositionMap::for_seat`]).
//!   The front speakers keep theirs, and the picture its voices. The listener
//!   is taken to face what is straight ahead of the main seat, not the wall
//!   in front of the other one.
//!
//! [`SeatStage`] plays it. It works on what goes to the room's speakers
//! alone: headphone listeners and stereo zones are made from the bed before
//! it. A change of seat fades from one pair of delays to the other, which
//! neither clicks nor bends the pitch.

use serde::{Deserialize, Serialize};

use crate::bass::BedSpeaker;
use crate::layout::wrap_azimuth;
use crate::placement::SPEED_OF_SOUND_M_S;
use crate::spatial::PositionMap;
use crate::vbap::Vec3;
use crate::{AudioBlock, SpeakerDescriptor};

/// Furthest seat from the main one, in metres.
pub const MAX_AWAY_M: f32 = 10.0;
/// Most that a close speaker is turned down.
pub const MAX_CUT_DB: f32 = 12.0;
/// Closer than this, a speaker counts as this far away.
const NEAREST_M: f32 = 0.3;
/// Less than this from the main seat is the main seat.
const MAIN_WITHIN_M: f32 = 0.005;
/// Speakers up to this far off centre say how far away the front is.
const FRONT_DEG: f32 = 60.0;
/// How long a change of seat takes.
const FADE_MS: u32 = 50;
/// Blocks are worked on in pieces of this many frames.
const PIECE: usize = 256;

/// A place to sit, in metres from the main seat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    /// To the right; negative to the left.
    pub right_m: f32,
    /// Towards the front; negative to the back.
    pub front_m: f32,
}

impl Seat {
    /// The seat the layout and the calibration are made for.
    pub const MAIN: Seat = Seat {
        right_m: 0.0,
        front_m: 0.0,
    };

    pub fn is_main(self) -> bool {
        self.right_m.hypot(self.front_m) < MAIN_WITHIN_M
    }

    pub fn validate(self) -> Result<(), String> {
        let away = self.right_m.hypot(self.front_m);
        if away.is_finite() && away <= MAX_AWAY_M {
            Ok(())
        } else {
            Err(format!(
                "a seat must be within {MAX_AWAY_M} m of the main seat"
            ))
        }
    }

    fn to(self, place: &Vec3) -> Vec3 {
        place.sub(&Vec3::new(self.right_m, self.front_m, 0.0))
    }
}

/// What is different about one speaker.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeakerChange {
    pub speaker_id: String,
    /// From the seat to the speaker.
    pub distance_m: f32,
    /// Added to the speaker's own delay and level.
    pub delay_ms: f32,
    pub gain_db: f32,
}

fn place_of(s: &SpeakerDescriptor) -> Vec3 {
    Vec3::from_spherical(s.azimuth, s.elevation, s.distance)
}

/// The extra delay and level of every speaker at `seat`. Give only speakers
/// that play: one that doesn't must not make the others wait.
pub fn changes(seat: Seat, speakers: &[SpeakerDescriptor]) -> Vec<SpeakerChange> {
    // How much further away than from the main seat, and the level lost.
    let moved: Vec<(f32, f32, f32)> = speakers
        .iter()
        .map(|s| {
            let from_main = place_of(s);
            let distance = seat.to(&from_main).length();
            let level = match s.is_subwoofer() {
                true => 0.0,
                false => {
                    let (now, before) = (distance.max(NEAREST_M), s.distance.max(NEAREST_M));
                    20.0 * (now / before).log10()
                }
            };
            (distance, distance - from_main.length(), level)
        })
        .collect();
    let furthest = moved.iter().map(|m| m.1).fold(f32::MIN, f32::max);
    let weakest = moved.iter().map(|m| m.2).fold(f32::MIN, f32::max);
    speakers
        .iter()
        .zip(moved)
        .map(|(s, (distance_m, further, lost))| SpeakerChange {
            speaker_id: s.id.clone(),
            distance_m,
            delay_ms: ((furthest - further) as f64 * 1000.0 / SPEED_OF_SOUND_M_S) as f32,
            gain_db: (lost - weakest).max(-MAX_CUT_DB),
        })
        .collect()
}

/// The speakers as they stand around a listener at `seat` who faces what is
/// straight ahead of the main seat, as far away as the front speakers.
pub fn seen_from(seat: Seat, speakers: &[SpeakerDescriptor]) -> Vec<SpeakerDescriptor> {
    let ahead = |front: bool| {
        let depths: Vec<f32> = speakers
            .iter()
            .filter(|s| !s.is_subwoofer() && (!front || s.azimuth.abs() <= FRONT_DEG))
            .map(|s| if front { place_of(s).y } else { s.distance })
            .collect();
        (!depths.is_empty()).then(|| depths.iter().sum::<f32>() / depths.len() as f32)
    };
    let front = ahead(true).or_else(|| ahead(false)).unwrap_or(1.0);
    // Next to the front or beyond it, they still face that way.
    let depth = (front - seat.front_m).max(NEAREST_M);
    let facing = (-seat.right_m).atan2(depth).to_degrees();
    speakers
        .iter()
        .map(|s| {
            let v = seat.to(&place_of(s));
            let flat = v.x.hypot(v.y);
            SpeakerDescriptor {
                azimuth: wrap_azimuth(v.x.atan2(v.y).to_degrees() - facing),
                elevation: v.z.atan2(flat).to_degrees(),
                distance: v.length(),
                ..s.clone()
            }
        })
        .collect()
}

/// One speaker's part of a [`SeatPlan`].
#[derive(Clone, Debug, PartialEq)]
struct Aligned {
    speaker_id: String,
    channel: usize,
    /// In frames.
    delay: usize,
    gain: f32,
}

/// What a seat changes on each channel of the bed. Equal plans sound the same.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatPlan {
    sample_rate: u32,
    /// Where surrounds and heights play; identity at the main seat.
    map: PositionMap,
    speakers: Vec<Aligned>,
}

impl SeatPlan {
    /// For a bed of `channels` channels, of which `bed` has the speakers'.
    pub fn new(seat: Seat, bed: &[BedSpeaker], channels: usize, sample_rate: u32) -> Self {
        let plays: Vec<&BedSpeaker> = bed.iter().filter(|s| s.plays).collect();
        let speakers: Vec<SpeakerDescriptor> = plays.iter().map(|s| s.speaker.clone()).collect();
        let wires: Vec<usize> = plays.iter().map(|s| s.channel).collect();
        let (map, changed) = if seat.is_main() {
            let all: Vec<Option<usize>> = (0..channels).map(Some).collect();
            (PositionMap::wiring(&all, channels), None)
        } else {
            let seen = seen_from(seat, &speakers);
            let map = PositionMap::for_seat(&speakers, &seen, &wires, channels);
            (map, Some(changes(seat, &speakers)))
        };
        let aligned = |(i, s): (usize, &SpeakerDescriptor)| {
            let change = changed.as_ref().map(|c| &c[i]);
            Aligned {
                speaker_id: s.id.clone(),
                channel: wires[i],
                delay: change.map_or(0, |c| {
                    (c.delay_ms as f64 * sample_rate as f64 / 1000.0).round() as usize
                }),
                gain: change.map_or(1.0, |c| 10f32.powf(c.gain_db / 20.0)),
            }
        };
        Self {
            sample_rate,
            map,
            speakers: speakers.iter().enumerate().map(aligned).collect(),
        }
    }

    fn changes_nothing(&self) -> bool {
        self.map.is_identity() && self.speakers.iter().all(|s| s.delay == 0 && s.gain == 1.0)
    }
}

/// Runs a [`SeatPlan`] block by block, in two steps with bass management
/// between them: [`SeatStage::place`] moves channels between speakers, so
/// that a small speaker's bass still finds its way, and [`SeatStage::align`]
/// delays and turns down what each speaker then plays.
///
/// Allocation-free once it has seen a block. At the main seat it does
/// nothing at all.
#[derive(Clone, Debug, Default)]
pub struct SeatStage {
    plan: Option<SeatPlan>,
    /// The map in use until the last change, to glide from.
    map_before: Option<PositionMap>,
    placed: Option<AudioBlock>,
    align: Option<Align>,
}

impl SeatStage {
    /// Use `plan` from the next block on; `None` leaves the sound as it is.
    /// Without `glide` the channels may mean something else than before. The
    /// same plan again changes nothing.
    pub fn set(&mut self, plan: Option<SeatPlan>, glide: bool) {
        if !glide {
            self.map_before = None;
        }
        if plan == self.plan {
            return;
        }
        let Some(new) = &plan else {
            *self = Self::default();
            return;
        };
        if let Some(old) = self.plan.as_ref().filter(|_| glide) {
            if old.map.outputs() == new.map.outputs() && old.map != new.map {
                // Two changes within a block glide from the one that was heard.
                self.map_before.get_or_insert_with(|| old.map.clone());
            }
        }
        match &mut self.align {
            Some(align) if align.sample_rate == new.sample_rate => align.change(&new.speakers),
            _ => self.align = Some(Align::new(new)),
        }
        self.plan = plan;
    }

    /// Forget the audio so far, as after a seek.
    pub fn reset(&mut self) {
        self.map_before = None;
        if let Some(align) = &mut self.align {
            align.reset();
        }
    }

    /// The bed as it is heard from the seat.
    pub fn place<'a>(&'a mut self, bed: &'a AudioBlock) -> &'a AudioBlock {
        let Some(plan) = &self.plan else { return bed };
        let before = self.map_before.take();
        if before.is_none() && plan.map.is_identity() {
            return bed;
        }
        let placed = self
            .placed
            .get_or_insert_with(|| AudioBlock::silence(0, 0, bed.sample_rate));
        match before {
            Some(before) => plan.map.process_from(&before, bed, placed),
            None => plan.map.process(bed, placed),
        }
        placed
    }

    /// Delay and turn down the speakers' channels of `block` in place.
    pub fn align(&mut self, block: &mut AudioBlock) {
        if let Some(align) = &mut self.align {
            align.process(block);
        }
    }

    /// Nothing is changed, and no change is under way.
    pub fn is_idle(&self) -> bool {
        self.map_before.is_none()
            && self.plan.as_ref().is_none_or(SeatPlan::changes_nothing)
            && self.align.as_ref().is_none_or(Align::is_idle)
    }
}

/// Delays and gains of all speakers.
type Setting = Vec<(usize, f32)>;

fn neutral(setting: &Setting) -> bool {
    setting.iter().all(|s| *s == (0, 1.0))
}

/// Delays and gains, read from what each speaker played last, so that any
/// two settings can be faded between.
#[derive(Clone, Debug)]
struct Align {
    sample_rate: u32,
    ids: Vec<String>,
    channels: Vec<usize>,
    now: Setting,
    /// Being faded to, and the frames of that done so far.
    next: Option<(Setting, usize)>,
    /// To fade to after that.
    queued: Option<Setting>,
    /// The newest frames of each speaker, in rings of `ring` frames.
    history: Vec<Vec<f32>>,
    ring: usize,
    /// Where in the rings the next frame goes.
    at: usize,
    /// Frames in the rings that can be read.
    filled: usize,
}

impl Align {
    /// Starts with `plan` in force.
    fn new(plan: &SeatPlan) -> Self {
        let longest = 2.0 * MAX_AWAY_M as f64 / SPEED_OF_SOUND_M_S;
        let ring = (longest * plan.sample_rate as f64).ceil() as usize + 1 + PIECE;
        Self {
            sample_rate: plan.sample_rate,
            ids: plan.speakers.iter().map(|s| s.speaker_id.clone()).collect(),
            channels: plan.speakers.iter().map(|s| s.channel).collect(),
            now: setting(&plan.speakers),
            next: None,
            queued: None,
            history: vec![vec![0.0; ring]; plan.speakers.len()],
            ring,
            at: 0,
            filled: ring,
        }
    }

    fn change(&mut self, speakers: &[Aligned]) {
        if !speakers.iter().map(|s| &s.speaker_id).eq(self.ids.iter()) {
            self.follow(speakers);
        }
        self.channels = speakers.iter().map(|s| s.channel).collect();
        let wanted = setting(speakers);
        let heading_for = match (&self.queued, &self.next) {
            (Some(s), _) | (None, Some((s, _))) => s,
            (None, None) => &self.now,
        };
        if wanted != *heading_for {
            self.queued = Some(wanted);
        }
    }

    /// Other speakers than before: those that stay sound on without a break,
    /// new ones start with what the plan gives them.
    fn follow(&mut self, speakers: &[Aligned]) {
        let old: Vec<Option<usize>> = speakers
            .iter()
            .map(|s| self.ids.iter().position(|id| *id == s.speaker_id))
            .collect();
        let carry = |from: &Setting| -> Setting {
            old.iter()
                .zip(setting(speakers))
                .map(|(i, new)| i.map_or(new, |i| from[i]))
                .collect()
        };
        self.now = carry(&self.now);
        self.next = self.next.take().map(|(s, done)| (carry(&s), done));
        self.queued = None;
        let ring = self.ring;
        self.history = old
            .iter()
            .map(|i| i.map_or_else(|| vec![0.0; ring], |i| self.history[i].clone()))
            .collect();
        self.ids = speakers.iter().map(|s| s.speaker_id.clone()).collect();
    }

    fn is_idle(&self) -> bool {
        self.next.is_none() && self.queued.is_none() && neutral(&self.now)
    }

    /// Silence came before the next block, and the newest setting holds.
    fn reset(&mut self) {
        if let Some(last) = self.queued.take().or(self.next.take().map(|(s, _)| s)) {
            self.now = last;
        }
        self.next = None;
        self.history.iter_mut().for_each(|h| h.fill(0.0));
        self.filled = self.ring;
    }

    fn process(&mut self, block: &mut AudioBlock) {
        if self.is_idle() {
            // What comes now isn't kept: nothing can be read until it is again.
            self.filled = 0;
            return;
        }
        let frames = block.frame_len();
        let mut from = 0;
        while from < frames {
            let n = (frames - from).min(PIECE);
            self.piece(block, from, n);
            from += n;
        }
    }

    fn piece(&mut self, block: &mut AudioBlock, from: usize, n: usize) {
        if self.next.is_none() {
            // Only once the rings reach back far enough: the start of the
            // sound would else come in with a click.
            let reach = |s: &Setting| s.iter().map(|(delay, _)| *delay).max().unwrap_or(0);
            if self
                .queued
                .as_ref()
                .is_some_and(|s| reach(s) <= self.filled)
            {
                self.next = self.queued.take().map(|s| (s, 0));
            }
        }
        let ring = self.ring;
        let fade = (self.sample_rate * FADE_MS / 1000).max(1) as usize;
        for (i, &c) in self.channels.iter().enumerate() {
            let Some(ch) = block.channels.get_mut(c) else {
                continue;
            };
            let history = &mut self.history[i];
            let ch = &mut ch[from..from + n];
            for (k, x) in ch.iter().enumerate() {
                history[(self.at + k) % ring] = *x;
            }
            let read = |k: usize, (delay, gain): (usize, f32)| {
                gain * history[(self.at + k + ring - delay.min(ring - PIECE)) % ring]
            };
            match &self.next {
                None => {
                    for (k, x) in ch.iter_mut().enumerate() {
                        *x = read(k, self.now[i]);
                    }
                }
                Some((next, done)) => {
                    for (k, x) in ch.iter_mut().enumerate() {
                        let t = ((done + k + 1) as f32 / fade as f32).min(1.0);
                        let new = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
                        *x = (1.0 - new) * read(k, self.now[i]) + new * read(k, next[i]);
                    }
                }
            }
        }
        self.at = (self.at + n) % ring;
        self.filled = (self.filled + n).min(ring);
        if let Some((next, done)) = self.next.take() {
            if done + n < fade {
                self.next = Some((next, done + n));
            } else {
                self.now = next;
            }
        }
    }
}

fn setting(speakers: &[Aligned]) -> Setting {
    speakers.iter().map(|s| (s.delay, s.gain)).collect()
}
