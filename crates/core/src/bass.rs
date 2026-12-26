// SPDX-License-Identifier: Apache-2.0

//! Bass management: the bass that small speakers cannot play goes to the
//! subwoofers, together with the LFE channel at its own gain.
//!
//! It works on the *bed* (one channel per layout speaker, plus one for the
//! LFE when the layout has no subwoofer) on its way to the room's speakers.
//! Stereo and headphone mixes are made from the bed before it, so they keep
//! every channel's full range.
//!
//! - A speaker is *large* (full range, the default) or *small*. A small one
//!   is crossed over with a 4th-order Linkwitz-Riley pair: its highs stay, its
//!   lows join the bass bus. The two halves add up to the original level.
//! - The LFE channels get [`BassSettings::lfe_gain_db`], +10 dB by default:
//!   they are recorded that much below the main channels.
//! - The bus is shared evenly between the subwoofers that play. They all
//!   get the same signal, which adds up at the listener, so each gets `1/n`.
//! - Without a subwoofer, the large speakers at the front take the bass and
//!   the LFE. Without those either, every speaker keeps its own bass and the
//!   LFE is left out: small speakers could not play it.
//!
//! A subwoofer's own level and delay are its route's trim and delay
//! ([`crate::router::Route`]), which calibration fills in.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::dsp::Biquad;
use crate::layout::{Label, Layer};
use crate::listener::Limiter;
use crate::spatial::pan_gains;
use crate::{AudioBlock, SpeakerDescriptor};

/// Crossover of a small speaker unless it is set.
pub const DEFAULT_CROSSOVER_HZ: f32 = 80.0;
pub const CROSSOVER_RANGE_HZ: RangeInclusive<f32> = 40.0..=250.0;
/// In-band gain of the LFE channel: it is recorded 10 dB below the others.
pub const DEFAULT_LFE_GAIN_DB: f32 = 10.0;
pub const LFE_GAIN_RANGE_DB: RangeInclusive<f32> = -20.0..=15.0;

/// Whether a speaker plays the bass itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerSize {
    /// Full range.
    #[default]
    Large,
    /// Bass below the crossover goes to the subwoofers.
    Small,
}

/// Bass management of one speaker, keyed by its layout id as routes are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeakerBass {
    pub speaker_id: String,
    #[serde(default)]
    pub size: SpeakerSize,
    /// Used while the speaker is small.
    #[serde(default = "default_crossover")]
    pub crossover_hz: f32,
}

fn default_crossover() -> f32 {
    DEFAULT_CROSSOVER_HZ
}

impl SpeakerBass {
    fn new(speaker_id: &str) -> Self {
        Self {
            speaker_id: speaker_id.to_string(),
            size: SpeakerSize::Large,
            crossover_hz: DEFAULT_CROSSOVER_HZ,
        }
    }
}

/// The user's bass management settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BassSettings {
    pub lfe_gain_db: f32,
    /// Speakers that differ from the default (large, 80 Hz).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub speakers: Vec<SpeakerBass>,
}

impl Default for BassSettings {
    fn default() -> Self {
        Self {
            lfe_gain_db: DEFAULT_LFE_GAIN_DB,
            speakers: Vec::new(),
        }
    }
}

impl BassSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        let within = |v: f32, r: &RangeInclusive<f32>| v.is_finite() && r.contains(&v);
        if !within(self.lfe_gain_db, &LFE_GAIN_RANGE_DB) {
            return Err(format!(
                "lfe_gain_db must be between {} and {}",
                LFE_GAIN_RANGE_DB.start(),
                LFE_GAIN_RANGE_DB.end()
            ));
        }
        for (i, s) in self.speakers.iter().enumerate() {
            if !within(s.crossover_hz, &CROSSOVER_RANGE_HZ) {
                return Err(format!(
                    "crossover_hz of {} must be between {} and {}",
                    s.speaker_id,
                    CROSSOVER_RANGE_HZ.start(),
                    CROSSOVER_RANGE_HZ.end()
                ));
            }
            if self.speakers[..i]
                .iter()
                .any(|p| p.speaker_id == s.speaker_id)
            {
                return Err(format!("speaker {} is listed twice", s.speaker_id));
            }
        }
        Ok(())
    }

    /// The settings of speaker `id`.
    pub fn speaker(&self, id: &str) -> SpeakerBass {
        self.speakers
            .iter()
            .find(|s| s.speaker_id == id)
            .cloned()
            .unwrap_or_else(|| SpeakerBass::new(id))
    }

    /// Set one speaker; the default is not stored.
    pub fn set_speaker(&mut self, speaker: SpeakerBass) {
        self.speakers.retain(|s| s.speaker_id != speaker.speaker_id);
        if speaker != SpeakerBass::new(&speaker.speaker_id) {
            self.speakers.push(speaker);
        }
    }
}

/// A layout speaker as bass management sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct BedSpeaker {
    pub speaker: SpeakerDescriptor,
    /// Its channel in the blocks to process.
    pub channel: usize,
    /// It has an output. Bass sent to a speaker without one would be lost.
    pub plays: bool,
}

/// What happens to each channel, worked out from the settings and the room.
/// Equal plans sound the same.
#[derive(Clone, Debug, PartialEq)]
pub struct BassPlan {
    sample_rate: u32,
    lfe_gain: f32,
    /// Channels that carry the LFE: the subwoofers', or an extra one.
    lfe: Vec<usize>,
    /// Channels that play the bus, with their share.
    outlets: Vec<(usize, f32)>,
    /// The outlets are subwoofers, not main speakers.
    to_subwoofers: bool,
    /// Small speakers (channel and id) by crossover: they share a low-pass.
    crossovers: Vec<(f32, Vec<(usize, String)>)>,
    /// The main speakers' channels.
    mains: Vec<usize>,
}

impl BassPlan {
    /// `lfe_channel` carries the LFE in a room without subwoofers.
    pub fn new(
        settings: &BassSettings,
        bed: &[BedSpeaker],
        lfe_channel: Option<usize>,
        sample_rate: u32,
    ) -> Self {
        let (subs, mains): (Vec<_>, Vec<_>) = bed.iter().partition(|s| s.speaker.is_subwoofer());
        let playing: Vec<usize> = subs.iter().filter(|s| s.plays).map(|s| s.channel).collect();
        let to_subwoofers = !playing.is_empty();
        let share = 1.0 / playing.len().max(1) as f32;
        let outlets: Vec<(usize, f32)> = if to_subwoofers {
            playing.iter().map(|&c| (c, share)).collect()
        } else {
            large_fronts(settings, &mains)
        };

        let mut crossovers: Vec<(f32, Vec<(usize, String)>)> = Vec::new();
        if !outlets.is_empty() {
            for m in mains.iter().filter(|m| m.plays) {
                let s = settings.speaker(&m.speaker.id);
                if s.size == SpeakerSize::Large {
                    continue;
                }
                let small = (m.channel, s.speaker_id);
                match crossovers.iter_mut().find(|(hz, _)| *hz == s.crossover_hz) {
                    Some((_, speakers)) => speakers.push(small),
                    None => crossovers.push((s.crossover_hz, vec![small])),
                }
            }
        }
        Self {
            sample_rate,
            lfe_gain: 10f32.powf(settings.lfe_gain_db / 20.0),
            lfe: subs
                .iter()
                .map(|s| s.channel)
                .chain(lfe_channel.filter(|_| subs.is_empty()))
                .collect(),
            outlets,
            to_subwoofers,
            crossovers,
            mains: mains.iter().map(|m| m.channel).collect(),
        }
    }

    /// Channels that play the LFE and the small speakers' bass; empty when
    /// there is no place for them.
    pub fn bass_channels(&self) -> impl Iterator<Item = usize> + Clone + '_ {
        self.outlets.iter().map(|(c, _)| *c)
    }

    /// Channels of the small speakers that are crossed over.
    pub fn crossed_channels(&self) -> impl Iterator<Item = usize> + '_ {
        self.crossovers
            .iter()
            .flat_map(|(_, speakers)| speakers.iter().map(|(c, _)| *c))
    }
}

/// A speaker this far off centre (degrees) still counts as a front one.
const FRONT_DEG: f32 = 75.0;

/// Where the bass goes without a subwoofer: to the large speakers at (or
/// nearest to) front left and right, half each. None of them, nowhere.
fn large_fronts(settings: &BassSettings, mains: &[&BedSpeaker]) -> Vec<(usize, f32)> {
    let large: Vec<&&BedSpeaker> = mains
        .iter()
        .filter(|m| m.plays && m.speaker.azimuth.abs() <= FRONT_DEG)
        .filter(|m| settings.speaker(&m.speaker.id).size == SpeakerSize::Large)
        .collect();
    let room: Vec<SpeakerDescriptor> = large.iter().map(|m| m.speaker.clone()).collect();
    let mut outlets: Vec<(usize, f32)> = Vec::new();
    for angle in [30, -30] {
        let front = Label::Position {
            layer: Layer::Middle,
            angle,
        };
        for (i, g) in pan_gains(front, &room) {
            let channel = large[i].channel;
            match outlets.iter_mut().find(|(c, _)| *c == channel) {
                Some((_, sum)) => *sum += g,
                None => outlets.push((channel, g)),
            }
        }
    }
    // The same signal from every one of them adds up in amplitude.
    let total: f32 = outlets.iter().map(|(_, g)| g).sum();
    outlets.iter_mut().for_each(|(_, g)| *g /= total);
    outlets
}

/// A 4th-order Linkwitz-Riley low- or high-pass: two equal Butterworth
/// biquads in a row.
#[derive(Clone, Debug)]
struct LinkwitzRiley([Biquad; 2]);

impl LinkwitzRiley {
    fn low_pass(hz: f32, sample_rate: u32) -> Self {
        let f = Biquad::butterworth_low_pass(hz, sample_rate);
        Self([f.clone(), f])
    }

    fn high_pass(hz: f32, sample_rate: u32) -> Self {
        let f = Biquad::butterworth_high_pass(hz, sample_rate);
        Self([f.clone(), f])
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let [a, b] = &mut self.0;
        b.process(a.process(x))
    }

    fn settle(&mut self) {
        self.0.iter_mut().for_each(Biquad::flush_tiny);
    }
}

#[derive(Clone, Debug)]
struct Crossover {
    low: LinkwitzRiley,
    /// Each small speaker's channel and its high-pass.
    high: Vec<(usize, LinkwitzRiley)>,
}

/// Runs a [`BassPlan`] block by block. Allocation-free once it has seen a
/// block of the largest size.
#[derive(Clone, Debug)]
pub struct BassManager {
    plan: BassPlan,
    crossovers: Vec<Crossover>,
    main_limiter: Limiter,
    sub_limiter: Limiter,
    /// What goes to the outlets, before their share.
    bus: Vec<f32>,
    /// The sum of the speakers that share a crossover.
    lows: Vec<f32>,
}

impl BassManager {
    pub fn new(plan: BassPlan) -> Self {
        let rate = plan.sample_rate;
        let crossovers = plan
            .crossovers
            .iter()
            .map(|(hz, speakers)| Crossover {
                low: LinkwitzRiley::low_pass(*hz, rate),
                high: speakers
                    .iter()
                    .map(|(c, _)| (*c, LinkwitzRiley::high_pass(*hz, rate)))
                    .collect(),
            })
            .collect();
        Self {
            plan,
            crossovers,
            main_limiter: Limiter::default(),
            sub_limiter: Limiter::default(),
            bus: Vec::new(),
            lows: Vec::new(),
        }
    }

    /// Carry on from `old`: what is the same in both plans, on whatever
    /// channel, sounds on without a break.
    fn carry_on(&mut self, old: &BassManager) {
        if old.plan.sample_rate != self.plan.sample_rate {
            return;
        }
        self.main_limiter = old.main_limiter.clone();
        self.sub_limiter = old.sub_limiter.clone();
        let ids = |s: &[(usize, String)]| s.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>();
        for (x, (hz, speakers)) in self.crossovers.iter_mut().zip(&self.plan.crossovers) {
            let before = old.crossovers.iter().zip(&old.plan.crossovers);
            let Some((was, (_, had))) = before.into_iter().find(|(_, (h, _))| h == hz) else {
                continue;
            };
            if ids(speakers) == ids(had) {
                x.low = was.low.clone();
            }
            for ((_, high), (_, id)) in x.high.iter_mut().zip(speakers) {
                if let Some(i) = had.iter().position(|(_, h)| h == id) {
                    *high = was.high[i].1.clone();
                }
            }
        }
    }

    /// Work on `block` in place. Channels it lacks are skipped.
    pub fn process(&mut self, block: &mut AudioBlock) {
        let frames = block.frame_len();
        let channels = &mut block.channels;
        let plan = &self.plan;

        // LFE channels that no subwoofer plays go to the bus.
        clear(&mut self.bus, frames);
        for &c in &plan.lfe {
            if plan.to_subwoofers && plan.outlets.iter().any(|(o, _)| *o == c) {
                continue;
            }
            if let Some(ch) = channels.get_mut(c) {
                add(&mut self.bus, ch, plan.lfe_gain);
                ch.fill(0.0);
            }
        }

        for x in &mut self.crossovers {
            clear(&mut self.lows, frames);
            for (c, high) in &mut x.high {
                let Some(ch) = channels.get_mut(*c) else {
                    continue;
                };
                add(&mut self.lows, ch, 1.0);
                ch.iter_mut().for_each(|v| *v = high.process(*v));
                high.settle();
            }
            for (b, &v) in self.bus.iter_mut().zip(&self.lows) {
                *b += x.low.process(v);
            }
            x.low.settle();
        }

        for &(c, share) in &plan.outlets {
            let Some(ch) = channels.get_mut(c) else {
                continue;
            };
            // A subwoofer's channel holds its part of the LFE.
            let own = if plan.to_subwoofers {
                plan.lfe_gain
            } else {
                1.0
            };
            for (v, &b) in ch.iter_mut().zip(&self.bus) {
                *v = own * *v + share * b;
            }
        }

        // The LFE gain, the sum and even a high-pass can go past full scale.
        // Subwoofers are limited apart from the main speakers, which are
        // limited together, so that the image does not move.
        if plan.to_subwoofers {
            self.sub_limiter
                .process_only(channels, plan.bass_channels());
        }
        if !plan.crossovers.is_empty() || !plan.to_subwoofers {
            self.main_limiter
                .process_only(channels, plan.mains.iter().copied());
        }
    }
}

fn clear(buf: &mut Vec<f32>, frames: usize) {
    buf.clear();
    buf.resize(frames, 0.0);
}

fn add(to: &mut [f32], from: &[f32], gain: f32) {
    for (t, &f) in to.iter_mut().zip(from) {
        *t += gain * f;
    }
}

/// Bass management as the engine uses it: the plan can change while audio
/// plays.
#[derive(Clone, Debug)]
pub struct BassStage {
    /// `None` passes the bed on as it is.
    now: Option<BassManager>,
    /// What was in force until the last change, to fade from.
    before: Option<Option<BassManager>>,
    scratch: AudioBlock,
}

impl Default for BassStage {
    fn default() -> Self {
        Self {
            now: None,
            before: None,
            scratch: AudioBlock::silence(0, 0, 0),
        }
    }
}

impl BassStage {
    /// Use `plan` from the next block on; `None` turns bass management off.
    /// With `glide` a change fades over that block; without, the speakers may
    /// be on other channels than before. The same plan again changes nothing.
    pub fn set(&mut self, plan: Option<BassPlan>, glide: bool) {
        if self.now.as_ref().map(|m| &m.plan) != plan.as_ref() {
            let mut new = plan.map(BassManager::new);
            if let (Some(new), Some(old)) = (&mut new, &self.now) {
                new.carry_on(old);
            }
            let old = std::mem::replace(&mut self.now, new);
            // Two changes within a block fade from the one that was heard.
            self.before.get_or_insert(old);
        }
        if !glide {
            self.before = None;
        }
    }

    pub fn plan(&self) -> Option<&BassPlan> {
        self.now.as_ref().map(|m| &m.plan)
    }

    /// Forget the audio so far, as after a seek.
    pub fn reset(&mut self) {
        self.before = None;
        if let Some(m) = &mut self.now {
            *m = BassManager::new(m.plan.clone());
        }
    }

    /// `bed` as the room's speakers get it.
    pub fn process(&mut self, bed: &AudioBlock, out: &mut AudioBlock) {
        copy(bed, out);
        if let Some(m) = &mut self.now {
            m.process(out);
        }
        let Some(before) = self.before.take() else {
            return;
        };
        copy(bed, &mut self.scratch);
        if let Some(mut m) = before {
            m.process(&mut self.scratch);
        }
        let step = 1.0 / bed.frame_len().max(1) as f32;
        for (new, old) in out.channels.iter_mut().zip(&self.scratch.channels) {
            for (i, (n, &o)) in new.iter_mut().zip(old).enumerate() {
                *n = o + (*n - o) * step * (i + 1) as f32;
            }
        }
    }
}

/// Copy a block into one that keeps its buffers.
fn copy(from: &AudioBlock, to: &mut AudioBlock) {
    to.sample_rate = from.sample_rate;
    to.channels.clone_from(&from.channels);
}
