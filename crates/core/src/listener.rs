// SPDX-License-Identifier: Apache-2.0

//! What one network speaker asks to hear, and the mix that gives it that.
//!
//! An Audio Ninja speaker (see [`crate::speaker_proto`]) can ask for a
//! [`RenderMode`]: one layout channel, a stereo mix or a headphone mix. It is
//! then a *listener*: it hears the room's audio next to the room's speakers
//! and is none of them. A [`ListenerMix`] makes what one request hears out of
//! the *bed*, the block with one channel per layout speaker that the renderer
//! produces.

use std::fmt;
use std::str::FromStr;

use serde::{Serialize, Serializer};

use crate::hrtf::{Head, Virtualizer};
use crate::layout::{is_valid_id, wrap_azimuth};
use crate::router::{stereo_zone_gains_for, ZoneDownmix};
use crate::{AudioBlock, SpeakerDescriptor};

/// What a speaker plays.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RenderMode {
    /// The channel of one layout speaker.
    Channel(String),
    /// A stereo downmix of the whole layout.
    StereoZone,
    /// The whole layout rendered for headphones.
    Binaural,
}

const CHANNEL: &str = "channel:";

impl RenderMode {
    /// Channels it is sent as.
    pub fn channels(&self) -> usize {
        match self {
            RenderMode::Channel(_) => 1,
            RenderMode::StereoZone | RenderMode::Binaural => 2,
        }
    }

    /// It carries the whole layout, not one speaker of it.
    pub fn is_mix(&self) -> bool {
        !matches!(self, RenderMode::Channel(_))
    }
}

impl fmt::Display for RenderMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderMode::Channel(id) => write!(f, "{CHANNEL}{id}"),
            RenderMode::StereoZone => f.write_str("stereo_zone"),
            RenderMode::Binaural => f.write_str("binaural"),
        }
    }
}

impl FromStr for RenderMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.trim() {
            "stereo_zone" => Ok(RenderMode::StereoZone),
            "binaural" => Ok(RenderMode::Binaural),
            other => match other.strip_prefix(CHANNEL) {
                Some(id) if is_valid_id(id) => Ok(RenderMode::Channel(id.to_string())),
                _ => Err(format!(
                    "unknown mode {other:?}: use {CHANNEL}<speaker id> (like {CHANNEL}FL), \
                     stereo_zone or binaural"
                )),
            },
        }
    }
}

impl Serialize for RenderMode {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// What a speaker asked for in its latest hello.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ListenerRequest {
    pub mode: RenderMode,
    /// Which way the listener faces, in degrees to the right of the layout's
    /// front: −180..=180. A mix is turned to match; a single channel is not.
    pub facing: i16,
}

impl ListenerRequest {
    /// Facing the layout's front, the default of every mode.
    pub fn new(mode: RenderMode) -> Self {
        Self { mode, facing: 0 }
    }

    /// Facing `degrees` to the right of the front.
    pub fn facing(mode: RenderMode, degrees: i16) -> Self {
        Self {
            facing: match mode {
                RenderMode::Channel(_) => 0,
                _ => wrap_azimuth(f32::from(degrees)) as i16,
            },
            mode,
        }
    }

    /// The request in a hello, if it holds one this version understands.
    pub fn from_hello(mode: Option<&str>, facing: i16) -> Option<Self> {
        Some(Self::facing(mode?.parse().ok()?, facing))
    }
}

/// Makes what one [`ListenerRequest`] hears. State carries across blocks.
#[derive(Clone, Debug)]
pub struct ListenerMix {
    kind: Kind,
    /// Speakers the mix was made for. The bed may have channels after these,
    /// which are not heard.
    width: usize,
    limiter: Limiter,
}

#[derive(Clone, Debug)]
enum Kind {
    /// Bed channel; `None` if the layout has no such speaker.
    Channel(Option<usize>),
    Stereo(ZoneDownmix),
    Binaural(Box<Virtualizer>),
}

impl ListenerMix {
    /// `speakers` says where each bed channel plays. Set `ears` when the bed
    /// itself is a headphone render (its front pair carries the two ears):
    /// a mix then passes that on instead of rendering it a second time.
    /// `head` is whose ears a headphone mix is for.
    pub fn new(
        request: &ListenerRequest,
        speakers: &[SpeakerDescriptor],
        ears: bool,
        head: &Head,
        sample_rate: u32,
    ) -> Self {
        let stereo = |facing: i16| {
            let gains = speakers.iter().map(|s| match facing {
                0 => stereo_zone_gains_for(s),
                f => stereo_zone_gains_for(&turned(s, f)),
            });
            Kind::Stereo(ZoneDownmix::from_gains(gains.collect()))
        };
        let kind = match &request.mode {
            RenderMode::Channel(id) => Kind::Channel(speakers.iter().position(|s| s.id == *id)),
            RenderMode::StereoZone | RenderMode::Binaural if ears => stereo(0),
            RenderMode::StereoZone => stereo(request.facing),
            RenderMode::Binaural => {
                let mut v = Virtualizer::for_speakers(head, sample_rate, speakers);
                // Facing right turns the room to the left.
                v.set_rotation(f32::from(request.facing));
                Kind::Binaural(Box::new(v))
            }
        };
        Self {
            kind,
            width: speakers.len(),
            limiter: Limiter::default(),
        }
    }

    /// False for a channel the layout does not have: it stays silent.
    pub fn is_heard(&self) -> bool {
        !matches!(self.kind, Kind::Channel(None))
    }

    /// Turn a block of the bed into `out`: one channel, or left and right.
    pub fn process(&mut self, bed: &AudioBlock, out: &mut AudioBlock) {
        let frames = bed.frame_len();
        out.sample_rate = bed.sample_rate;
        let fits = bed.channels.len() >= self.width;
        match &mut self.kind {
            Kind::Channel(index) => {
                out.channels.resize_with(1, Vec::new);
                let ch = &mut out.channels[0];
                ch.clear();
                match index.and_then(|i| bed.channels.get(i)).filter(|_| fits) {
                    Some(src) => ch.extend_from_slice(src),
                    None => ch.resize(frames, 0.0),
                }
                return; // limited already, as the speaker's own channel is
            }
            Kind::Binaural(v) if fits => {
                let (left, right) = v.process(&bed.channels[..self.width]);
                out.channels = vec![left, right];
            }
            Kind::Stereo(mix) if fits => mix.process(bed, out),
            _ => out.channels = vec![vec![0.0; frames]; 2],
        }
        self.limiter.process(&mut out.channels);
    }
}

/// `speaker` as seen by a listener facing `facing` degrees to the right.
fn turned(speaker: &SpeakerDescriptor, facing: i16) -> SpeakerDescriptor {
    if speaker.is_subwoofer() {
        return speaker.clone();
    }
    SpeakerDescriptor {
        // The label names the direction from the front.
        label: None,
        azimuth: wrap_azimuth(speaker.azimuth - f32::from(facing)),
        ..speaker.clone()
    }
}

/// Keeps the sum of many speakers under full scale, all its channels alike
/// so that the image does not move.
#[derive(Clone, Debug)]
pub struct Limiter {
    gain: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self { gain: 1.0 }
    }
}

/// −0.1 dBFS.
const CEILING: f32 = 0.988_553_1;
/// Gain won back per block of 1024 frames after a peak.
const RELEASE: f32 = 0.05;
/// The gain moves to its new value over this many frames.
const ATTACK_FRAMES: usize = 64;

impl Limiter {
    /// Limit `channels` together.
    pub fn process(&mut self, channels: &mut [Vec<f32>]) {
        self.process_only(channels, 0..channels.len());
    }

    /// Limit the channels `only` lists together, and leave the others alone.
    pub(crate) fn process_only(
        &mut self,
        channels: &mut [Vec<f32>],
        only: impl Iterator<Item = usize> + Clone,
    ) {
        let limited = || only.clone().filter_map(|c| channels.get(c));
        let frames = limited().map(Vec::len).max().unwrap_or(0);
        let peak = limited().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        let fits = if peak > CEILING { CEILING / peak } else { 1.0 };
        let from = self.gain;
        let to = fits.min(from + RELEASE * frames as f32 / 1024.0);
        self.gain = to;
        if from == 1.0 && to == 1.0 {
            return;
        }
        for c in only {
            let Some(ch) = channels.get_mut(c) else {
                continue;
            };
            for (i, x) in ch.iter_mut().enumerate() {
                let t = ((i + 1) as f32 / ATTACK_FRAMES as f32).min(1.0);
                *x = (*x * (from + (to - from) * t)).clamp(-CEILING, CEILING);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SpeakerLayout;

    const RATE: u32 = 48_000;

    fn preset(name: &str) -> Vec<SpeakerDescriptor> {
        SpeakerLayout::from_preset(name).unwrap().speakers
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// What `request` hears of a high tone on speaker `id` alone.
    fn heard(request: ListenerRequest, speakers: &[SpeakerDescriptor], id: &str) -> Vec<f32> {
        heard_by(&Head::Sphere, request, speakers, id)
    }

    fn heard_by(
        head: &Head,
        request: ListenerRequest,
        speakers: &[SpeakerDescriptor],
        id: &str,
    ) -> Vec<f32> {
        let mut bed = AudioBlock::silence(speakers.len(), 4800, RATE);
        let ch = speakers.iter().position(|s| s.id == id).unwrap();
        for (i, x) in bed.channels[ch].iter_mut().enumerate() {
            *x = 0.25 * (std::f32::consts::TAU * 6000.0 * i as f32 / RATE as f32).sin();
        }
        let mut out = AudioBlock::silence(0, 0, RATE);
        ListenerMix::new(&request, speakers, false, head, RATE).process(&bed, &mut out);
        assert_eq!(out.channels.len(), request.mode.channels());
        assert!(out.channels.iter().all(|c| c.len() == 4800));
        out.channels.iter().map(|c| rms(&c[1000..])).collect()
    }

    #[test]
    fn test_modes_as_text() {
        for (text, mode, channels) in [
            ("channel:FL", RenderMode::Channel("FL".into()), 1),
            ("stereo_zone", RenderMode::StereoZone, 2),
            ("binaural", RenderMode::Binaural, 2),
        ] {
            assert_eq!(text.parse(), Ok(mode.clone()));
            assert_eq!(mode.to_string(), text);
            assert_eq!(serde_json::to_value(&mode).unwrap(), text);
            assert_eq!(mode.channels(), channels);
        }
        for bad in ["", "channel:", "channel:a b", "stereo", "Binaural"] {
            assert!(bad.parse::<RenderMode>().is_err(), "{bad:?}");
        }
        assert_eq!(ListenerRequest::from_hello(Some("ambisonic"), 0), None);
        assert_eq!(ListenerRequest::from_hello(None, 90), None);
        let r = ListenerRequest::from_hello(Some("binaural"), 270).unwrap();
        assert_eq!(r.facing, -90);
        let r = ListenerRequest::from_hello(Some("channel:FL"), 90).unwrap();
        assert_eq!(r.facing, 0, "one channel has no direction");
    }

    #[test]
    fn test_one_channel_is_copied() {
        let room = preset("5.1");
        let sl = ListenerRequest::new(RenderMode::Channel("SL".into()));
        let level = heard(sl.clone(), &room, "SL");
        assert!((level[0] - 0.25 / 2f32.sqrt()).abs() < 1e-3, "{level:?}");
        assert_eq!(heard(sl, &room, "SR"), [0.0]);
        let gone = ListenerRequest::new(RenderMode::Channel("TFL".into()));
        assert!(!ListenerMix::new(&gone, &room, false, &Head::Sphere, RATE).is_heard());
        assert_eq!(heard(gone, &room, "SL"), [0.0]);
    }

    #[test]
    fn test_mixes_carry_every_speaker_on_its_side() {
        let room = preset("7.1.4");
        for (mode, head) in [
            (RenderMode::StereoZone, Head::Sphere),
            (RenderMode::Binaural, Head::Sphere),
            (RenderMode::Binaural, Head::standard()),
        ] {
            for s in &room {
                let request = ListenerRequest::new(mode.clone());
                let level = heard_by(&head, request, &room, &s.id);
                let (l, r) = (level[0], level[1]);
                let what = format!("{mode} {head:?} {}: {l} {r}", s.id);
                // One tone can fall where a real ear hears little.
                let (least, more) = match head {
                    Head::Sphere => (0.05, 1.3),
                    Head::Measured(_) => (0.01, 1.1),
                };
                if s.is_subwoofer() {
                    assert!((l - r).abs() < 1e-5, "{what}");
                } else if s.azimuth < -5.0 {
                    assert!(l > least && l > more * r, "{what}");
                } else if s.azimuth > 5.0 {
                    assert!(r > least && r > more * l, "{what}");
                } else {
                    assert!(l > least && (l - r).abs() < 1e-3, "{what}");
                }
            }
        }
    }

    #[test]
    fn test_a_height_is_less_to_the_side_than_ear_height() {
        let mut room = preset("stereo");
        let ratio = |room: &[SpeakerDescriptor]| {
            let l = heard(ListenerRequest::new(RenderMode::Binaural), room, "FL");
            l[0] / l[1]
        };
        let ear = ratio(&room);
        room[0].elevation = 80.0;
        let height = ratio(&room);
        assert!(height > 1.0 && height < 0.5 * ear, "{ear} {height}");
    }

    #[test]
    fn test_facing_turns_the_room() {
        let room = preset("5.1");
        for mode in [RenderMode::StereoZone, RenderMode::Binaural] {
            // Facing right, the front centre is on the left.
            let l = heard(ListenerRequest::facing(mode.clone(), 90), &room, "C");
            assert!(l[0] > 0.05 && l[0] > 3.0 * l[1], "{mode}: {l:?}");
            // Facing back, left is right.
            let l = heard(ListenerRequest::facing(mode.clone(), 180), &room, "FL");
            assert!(l[1] > 0.05 && l[1] > 1.3 * l[0], "{mode}: {l:?}");
        }
        // Subwoofers stay as they are.
        let a = heard(ListenerRequest::new(RenderMode::Binaural), &room, "LFE");
        let b = heard(
            ListenerRequest::facing(RenderMode::Binaural, 90),
            &room,
            "LFE",
        );
        assert_eq!(a, b);
    }

    #[test]
    fn test_a_headphone_bed_is_not_rendered_twice() {
        let room = preset("5.1");
        let mut bed = AudioBlock::silence(room.len(), 512, RATE);
        bed.channels[0] = (0..512).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
        bed.channels[1] = (0..512).map(|i| (i as f32 * 0.2).sin() * 0.5).collect();
        let mut out = AudioBlock::silence(0, 0, RATE);
        let request = ListenerRequest::facing(RenderMode::Binaural, 90);
        ListenerMix::new(&request, &room, true, &Head::Sphere, RATE).process(&bed, &mut out);
        assert_eq!(out.channels, bed.channels[..2]);
    }

    #[test]
    fn test_a_full_room_stays_under_full_scale_without_moving() {
        let room = preset("7.1.4");
        let tone: Vec<f32> = (0..1024).map(|i| (i as f32 * 0.05).sin()).collect();
        for mode in [RenderMode::StereoZone, RenderMode::Binaural] {
            let mut mix = ListenerMix::new(
                &ListenerRequest::new(mode),
                &room,
                false,
                &Head::Sphere,
                RATE,
            );
            let mut out = AudioBlock::silence(0, 0, RATE);
            let mut bed = AudioBlock::silence(room.len(), 0, RATE);
            bed.channels.fill(tone.clone());
            for _ in 0..4 {
                mix.process(&bed, &mut out);
                assert!(out.channels.iter().flatten().all(|x| x.abs() <= CEILING));
            }
            // Loud, not crushed; left and right as alike as the room is.
            assert!(rms(&out.channels[0]) > 0.5);
            assert!((rms(&out.channels[0]) - rms(&out.channels[1])).abs() < 1e-3);
            // The gain comes back after the peak.
            bed.channels.fill(tone.iter().map(|x| x * 0.01).collect());
            for _ in 0..30 {
                mix.process(&bed, &mut out);
            }
            assert_eq!(mix.limiter.gain, 1.0);
        }
    }

    #[test]
    fn test_a_bed_that_is_too_narrow_is_silence() {
        let room = preset("5.1");
        for mode in [
            RenderMode::Channel("FL".into()),
            RenderMode::StereoZone,
            RenderMode::Binaural,
        ] {
            let mut mix = ListenerMix::new(
                &ListenerRequest::new(mode.clone()),
                &room,
                false,
                &Head::Sphere,
                RATE,
            );
            let mut bed = AudioBlock::silence(2, 64, RATE);
            bed.channels[0].fill(0.5);
            let mut out = AudioBlock::silence(0, 0, RATE);
            mix.process(&bed, &mut out);
            assert_eq!(out.channels, vec![vec![0.0; 64]; mode.channels()]);
        }
    }
}
