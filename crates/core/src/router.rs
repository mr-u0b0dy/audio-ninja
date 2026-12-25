// SPDX-License-Identifier: Apache-2.0

//! Speaker → sink channel routing with per-speaker EQ, trim and delay.
//!
//! The renderer produces a *bed*: one channel per layout speaker, in layout
//! order. The router copies each speaker's channel onto the sink channel it is
//! wired to, applying its parametric EQ, a gain trim and a delay. Several speakers may share one
//! sink channel (they are summed); a speaker without a route is silent.
//!
//! `process` is allocation-free once its output blocks have been sized.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::dsp::{Biquad, PeqBand};
use crate::meter::{linear_to_dbfs, ChannelLevels};
use crate::AudioBlock;

/// Allowed trim, in dB.
pub const TRIM_RANGE_DB: RangeInclusive<f32> = -60.0..=12.0;
/// Longest delay, in milliseconds.
pub const MAX_DELAY_MS: f32 = 500.0;
/// Most EQ bands on one speaker.
pub const MAX_PEQ_BANDS: usize = 10;
/// Allowed EQ band centre, gain and Q.
pub const PEQ_FREQ_HZ: RangeInclusive<f32> = 20.0..=20_000.0;
pub const PEQ_GAIN_DB: RangeInclusive<f32> = -24.0..=12.0;
pub const PEQ_Q: RangeInclusive<f32> = 0.1..=20.0;

/// One speaker's wiring.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub speaker_id: String,
    pub sink_id: String,
    /// Zero-based channel on the sink.
    pub channel: usize,
    #[serde(default)]
    pub trim_db: f32,
    #[serde(default)]
    pub delay_ms: f32,
    /// Parametric EQ, applied before trim and delay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peq: Vec<PeqBand>,
}

/// What the router needs to know about a sink.
#[derive(Clone, Debug, PartialEq)]
pub struct SinkSlot {
    pub id: String,
    pub channels: usize,
    /// Sinks that downmix internally cannot take discrete speaker routes.
    pub discrete: bool,
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum RouteError {
    #[error("speaker {0} is not in the layout")]
    UnknownSpeaker(String),
    #[error("unknown sink: {0}")]
    UnknownSink(String),
    #[error("sink {sink_id} has {channels} channels; channel {channel} does not exist")]
    ChannelOutOfRange {
        sink_id: String,
        channel: usize,
        channels: usize,
    },
    #[error("sink {0} cannot carry discrete speaker channels (a stereo zone plays the whole layout: add it to the zones instead)")]
    NotDiscrete(String),
    #[error("{0}")]
    OutOfRange(String),
    #[error("speaker {0} is routed more than once")]
    Duplicate(String),
}

/// Check routes against the layout's speakers and the available sinks.
pub fn validate_routes(
    routes: &[Route],
    speakers: &[String],
    sinks: &[SinkSlot],
) -> Result<(), RouteError> {
    for (i, r) in routes.iter().enumerate() {
        if !speakers.contains(&r.speaker_id) {
            return Err(RouteError::UnknownSpeaker(r.speaker_id.clone()));
        }
        if routes[..i].iter().any(|p| p.speaker_id == r.speaker_id) {
            return Err(RouteError::Duplicate(r.speaker_id.clone()));
        }
        let sink = sinks
            .iter()
            .find(|s| s.id == r.sink_id)
            .ok_or_else(|| RouteError::UnknownSink(r.sink_id.clone()))?;
        if !sink.discrete {
            return Err(RouteError::NotDiscrete(r.sink_id.clone()));
        }
        if r.channel >= sink.channels {
            return Err(RouteError::ChannelOutOfRange {
                sink_id: r.sink_id.clone(),
                channel: r.channel,
                channels: sink.channels,
            });
        }
        if !r.trim_db.is_finite() || !TRIM_RANGE_DB.contains(&r.trim_db) {
            return Err(RouteError::OutOfRange(format!(
                "trim_db for {} must be between {} and {} dB",
                r.speaker_id,
                TRIM_RANGE_DB.start(),
                TRIM_RANGE_DB.end()
            )));
        }
        if !r.delay_ms.is_finite() || !(0.0..=MAX_DELAY_MS).contains(&r.delay_ms) {
            return Err(RouteError::OutOfRange(format!(
                "delay_ms for {} must be between 0 and {MAX_DELAY_MS} ms",
                r.speaker_id
            )));
        }
        validate_peq(&r.speaker_id, &r.peq)?;
    }
    Ok(())
}

fn validate_peq(speaker: &str, bands: &[PeqBand]) -> Result<(), RouteError> {
    if bands.len() > MAX_PEQ_BANDS {
        return Err(RouteError::OutOfRange(format!(
            "{speaker} has {} EQ bands; at most {MAX_PEQ_BANDS} are allowed",
            bands.len()
        )));
    }
    let within = |v: f32, r: &RangeInclusive<f32>| v.is_finite() && r.contains(&v);
    for b in bands {
        if !within(b.freq_hz, &PEQ_FREQ_HZ)
            || !within(b.gain_db, &PEQ_GAIN_DB)
            || !within(b.q, &PEQ_Q)
        {
            return Err(RouteError::OutOfRange(format!(
                "EQ band on {speaker} must have freq_hz {}–{}, gain_db {}–{} and q {}–{}",
                PEQ_FREQ_HZ.start(),
                PEQ_FREQ_HZ.end(),
                PEQ_GAIN_DB.start(),
                PEQ_GAIN_DB.end(),
                PEQ_Q.start(),
                PEQ_Q.end()
            )));
        }
    }
    Ok(())
}

/// A fixed delay of `len` samples.
#[derive(Clone, Debug)]
struct DelayLine {
    buf: Vec<f32>,
    pos: usize,
}

impl DelayLine {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len],
            pos: 0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        if self.buf.is_empty() {
            return x;
        }
        let y = self.buf[self.pos];
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % self.buf.len();
        y
    }
}

#[derive(Clone, Debug)]
struct CompiledRoute {
    speaker: usize,
    sink: usize,
    channel: usize,
    eq: Vec<Biquad>,
    gain: f32,
    delay: DelayLine,
}

/// Applies a validated set of routes block by block.
#[derive(Clone, Debug)]
pub struct ChannelRouter {
    speakers: Vec<String>,
    sinks: Vec<SinkSlot>,
    routes: Vec<CompiledRoute>,
    levels: Vec<ChannelLevels>,
    bypass: bool,
}

impl ChannelRouter {
    pub fn new(
        routes: &[Route],
        speakers: &[String],
        sinks: &[SinkSlot],
        sample_rate: u32,
    ) -> Result<Self, RouteError> {
        validate_routes(routes, speakers, sinks)?;
        let compiled = routes
            .iter()
            .map(|r| CompiledRoute {
                speaker: speakers.iter().position(|s| *s == r.speaker_id).unwrap(),
                sink: sinks.iter().position(|s| s.id == r.sink_id).unwrap(),
                channel: r.channel,
                eq: r
                    .peq
                    .iter()
                    .map(|b| {
                        // Keep the band below Nyquist at low sample rates.
                        let freq_hz = b.freq_hz.min(0.45 * sample_rate as f32);
                        Biquad::peq(&PeqBand { freq_hz, ..*b }, sample_rate)
                    })
                    .collect(),
                gain: 10f32.powf(r.trim_db / 20.0),
                delay: DelayLine::new(
                    (r.delay_ms as f64 * sample_rate as f64 / 1000.0).round() as usize
                ),
            })
            .collect();
        Ok(Self {
            speakers: speakers.to_vec(),
            sinks: sinks.to_vec(),
            routes: compiled,
            levels: vec![ChannelLevels::default(); speakers.len()],
            bypass: false,
        })
    }

    pub fn speakers(&self) -> &[String] {
        &self.speakers
    }

    pub fn sinks(&self) -> &[SinkSlot] {
        &self.sinks
    }

    /// Route one block. `bed` has one channel per speaker; `out` receives one
    /// block per sink, `sinks[i].channels` wide and as long as `bed`.
    pub fn process(&mut self, bed: &AudioBlock, out: &mut Vec<AudioBlock>) {
        let frames = bed.frame_len();
        out.resize_with(self.sinks.len(), || {
            AudioBlock::silence(0, 0, bed.sample_rate)
        });
        for (block, slot) in out.iter_mut().zip(&self.sinks) {
            block.sample_rate = bed.sample_rate;
            block.channels.resize_with(slot.channels, Vec::new);
            for ch in &mut block.channels {
                ch.clear();
                ch.resize(frames, 0.0);
            }
        }
        for l in &mut self.levels {
            *l = ChannelLevels::default();
        }

        for r in &mut self.routes {
            let Some(input) = bed.channels.get(r.speaker) else {
                continue;
            };
            let dst = &mut out[r.sink].channels[r.channel];
            let mut peak = 0.0f32;
            let mut sum_sq = 0.0f64;
            for (d, &x) in dst.iter_mut().zip(input) {
                let y = if self.bypass {
                    x
                } else {
                    let x = r.eq.iter_mut().fold(x, |x, f| f.process(x));
                    r.delay.process(x * r.gain)
                };
                *d += y;
                peak = peak.max(y.abs());
                sum_sq += (y as f64) * (y as f64);
            }
            let rms = if frames > 0 {
                (sum_sq / frames as f64).sqrt() as f32
            } else {
                0.0
            };
            self.levels[r.speaker] = ChannelLevels {
                peak_db: linear_to_dbfs(peak),
                rms_db: linear_to_dbfs(rms),
                clipped: peak >= 1.0,
            };
        }
    }

    /// Clear the delay lines, e.g. after a seek, so old audio is not replayed.
    pub fn reset(&mut self) {
        for r in &mut self.routes {
            r.delay.buf.fill(0.0);
            r.delay.pos = 0;
            r.eq.iter_mut().for_each(Biquad::reset);
        }
        for l in &mut self.levels {
            *l = ChannelLevels::default();
        }
    }

    /// Pass every speaker straight to its sink channel, ignoring EQ, trim
    /// and delay (for measuring the bare speaker). Clears the filter state.
    pub fn set_bypass(&mut self, bypass: bool) {
        if self.bypass != bypass {
            self.bypass = bypass;
            self.reset();
        }
    }

    /// Per-speaker levels of the last block, after trim and delay.
    /// Unrouted speakers read silence.
    pub fn speaker_levels(&self) -> &[ChannelLevels] {
        &self.levels
    }
}

/// Gain of the centre, and of surrounds and heights into their own side,
/// when folding a layout into stereo (ITU-R BS.775 style, −3 dB).
const ZONE_SIDE_GAIN: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// How one layout speaker folds into a stereo zone: `(left, right)` gains.
///
/// Decided from the speaker id alone, for callers that only have ids (the
/// daemon uses [`stereo_zone_gains_for`] once it has the layout): `FL`/`L` and `FR`/`R` go straight to their side;
/// the centre (`C`, `FC`, `TC`, …) goes to both at −3 dB; any other id
/// ending in `L` or `R` (surrounds, rears, wides, heights) goes to that side
/// at −3 dB; LFE (`LFE…`, `SUB`, `SW`) is left out, as in the ITU downmix;
/// anything else is treated as a centre speaker.
pub fn stereo_zone_gains(speaker_id: &str) -> (f32, f32) {
    let id = speaker_id.trim().to_ascii_uppercase();
    match id.as_str() {
        "FL" | "L" => (1.0, 0.0),
        "FR" | "R" => (0.0, 1.0),
        _ if id.starts_with("LFE") || id == "SUB" || id == "SW" => (0.0, 0.0),
        "C" | "FC" | "TC" | "TFC" | "TBC" | "BC" => (ZONE_SIDE_GAIN, ZONE_SIDE_GAIN),
        _ if id.ends_with('L') => (ZONE_SIDE_GAIN, 0.0),
        _ if id.ends_with('R') => (0.0, ZONE_SIDE_GAIN),
        _ => (ZONE_SIDE_GAIN, ZONE_SIDE_GAIN),
    }
}

/// How one layout speaker folds into a stereo zone, from what layout model
/// v2 knows about it rather than its id: a subwoofer is left out; a speaker
/// within 5° of straight ahead or behind goes to both sides at −3 dB; the
/// main front pair (ear height, within 45° of ahead) goes straight to its
/// side; everything else goes to its side at −3 dB. The direction comes from
/// the speaker's BS.2051 label when it has one, otherwise from its position.
///
/// For the presets this gives the same gains as [`stereo_zone_gains`] does
/// for their ids.
pub fn stereo_zone_gains_for(speaker: &crate::SpeakerDescriptor) -> (f32, f32) {
    use crate::layout::{wrap_azimuth, Label, Layer};
    if speaker.is_subwoofer() {
        return (0.0, 0.0);
    }
    let (azimuth, ear_height) = match speaker.label.as_deref().and_then(Label::parse) {
        Some(Label::Lfe(_)) => return (0.0, 0.0),
        Some(l @ Label::Position { layer, .. }) => (l.nominal().0, layer == Layer::Middle),
        None => (speaker.azimuth, speaker.elevation.abs() < 10.0),
    };
    let a = wrap_azimuth(azimuth);
    if a.abs() <= 5.0 || a.abs() >= 175.0 {
        return (ZONE_SIDE_GAIN, ZONE_SIDE_GAIN);
    }
    let gain = if ear_height && a.abs() <= 45.0 {
        1.0
    } else {
        ZONE_SIDE_GAIN
    };
    if a < 0.0 {
        (gain, 0.0)
    } else {
        (0.0, gain)
    }
}

/// The stereo-zone path: folds the whole layout (one bed channel per
/// speaker, in layout order) into the two channels a stereo-zone sink
/// plays. Zone sinks get no per-speaker routes; they always carry the full
/// layout, so nothing is lost on a speaker that can only play stereo.
///
/// `process` is allocation-free once its output block has been sized.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneDownmix {
    gains: Vec<(f32, f32)>,
}

impl ZoneDownmix {
    /// Gains decided from the speaker ids ([`stereo_zone_gains`]).
    pub fn new(speakers: &[String]) -> Self {
        Self {
            gains: speakers.iter().map(|s| stereo_zone_gains(s)).collect(),
        }
    }

    /// Gains decided from each speaker's label, kind and position
    /// ([`stereo_zone_gains_for`]), in layout order.
    pub fn from_layout(layout: &crate::SpeakerLayout) -> Self {
        Self::from_gains(layout.speakers.iter().map(stereo_zone_gains_for).collect())
    }

    /// Explicit `(left, right)` gains, one per speaker in layout order.
    pub fn from_gains(gains: Vec<(f32, f32)>) -> Self {
        Self { gains }
    }

    /// The `(left, right)` gain of each speaker, in layout order.
    pub fn gains(&self) -> &[(f32, f32)] {
        &self.gains
    }

    /// Fold `bed` into `out` (two channels, as long as `bed`). Bed channels
    /// beyond the layout are ignored.
    pub fn process(&self, bed: &AudioBlock, out: &mut AudioBlock) {
        let frames = bed.frame_len();
        out.sample_rate = bed.sample_rate;
        out.channels.resize_with(2, Vec::new);
        for ch in &mut out.channels {
            ch.clear();
            ch.resize(frames, 0.0);
        }
        let (left, right) = out.channels.split_at_mut(1);
        let (left, right) = (&mut left[0], &mut right[0]);
        for (input, &(gl, gr)) in bed.channels.iter().zip(&self.gains) {
            if gl != 0.0 {
                for (o, &x) in left.iter_mut().zip(input) {
                    *o += gl * x;
                }
            }
            if gr != 0.0 {
                for (o, &x) in right.iter_mut().zip(input) {
                    *o += gr * x;
                }
            }
        }
    }
}
