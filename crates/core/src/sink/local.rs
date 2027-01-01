// SPDX-License-Identifier: Apache-2.0

//! How a local output is used: as ordinary wired speakers, as a *stereo zone*,
//! or, for a Bluetooth speaker, as one speaker of the layout.
//!
//! A Bluetooth speaker plays stereo or mono and is late, so it is a stereo zone
//! unless the user says otherwise. Any other device with two channels can be
//! marked as one. Both get a downmix of the whole layout.
//!
//! The choices are kept per sink id for the whole process, so they hold while
//! a device is away. They apply to `cpal:`, `bluetooth:` and `null` sinks.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::{RingSink, SinkError, SinkInfo, SinkShared, SpeakerSink};

/// What a Bluetooth output is taken to need from being handed audio until it
/// is heard, when nothing better is known.
pub const DEFAULT_BLUETOOTH_LATENCY_MS: u32 = 200;
/// The same for LE Audio: a radio link of 20 to 100 ms, by how safely it is set
/// to play, and the 40 ms that devices usually wait to play together.
pub const DEFAULT_LE_AUDIO_LATENCY_MS: u32 = 100;
/// Longest latency that can be set. The rings of the other outputs hold
/// 500 ms, which has to cover this and the usual queue.
pub const MAX_LATENCY_MS: u32 = 350;
/// A Bluetooth device that reports less than this leaves its radio link out.
const PLAUSIBLE_BLUETOOTH_NS: u64 = 100_000_000;
const PLAUSIBLE_LE_AUDIO_NS: u64 = 50_000_000;

/// How a local output is connected, as far as the system tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "audio-backends"), allow(dead_code))]
pub(crate) enum Link {
    Wired,
    /// Classic Bluetooth, or Bluetooth of a kind that isn't told.
    Classic,
    LeAudio,
}

/// How a local output is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputUse {
    /// Every channel is a speaker of its own.
    Speakers,
    /// It plays a stereo downmix of the whole layout.
    StereoZone,
    /// It is one speaker of the layout, on all its channels. Everything else
    /// waits for it.
    OneSpeaker,
}

impl OutputUse {
    pub const NAMES: [&'static str; 3] = ["speakers", "stereo_zone", "one_speaker"];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "speakers" => Some(Self::Speakers),
            "stereo_zone" => Some(Self::StereoZone),
            "one_speaker" => Some(Self::OneSpeaker),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// What the user chose for one local output; `None` leaves it to us.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutputSettings {
    /// It is (not) a Bluetooth device, where that cannot be told.
    pub bluetooth: Option<bool>,
    pub use_as: Option<OutputUse>,
    /// Time from handing it audio until it is heard.
    pub latency_ms: Option<u32>,
}

/// Which speaker each channel of a device is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelOrder {
    /// As in WAVE files, and as everything here has it: front left and right,
    /// centre, LFE, then the surrounds (backs before sides).
    #[default]
    Wave,
    /// ALSA's: the first two surrounds come before the centre and the LFE.
    Alsa,
}

impl ChannelOrder {
    /// The device's channel for `channel` of `channels` in WAVE order.
    pub fn device_channel(self, channel: usize, channels: usize) -> usize {
        let order: &[usize] = match (self, channels) {
            (Self::Wave, _) | (_, ..=4) => &[],
            // L R C Ls Rs → L R Ls Rs C
            (Self::Alsa, 5) => &[0, 1, 4, 2, 3],
            // L R C LFE Cs Ls Rs → L R Ls Rs C LFE Cs
            (Self::Alsa, 7) => &[0, 1, 4, 5, 6, 2, 3],
            // L R C LFE Ls Rs … → L R Ls Rs C LFE …
            (Self::Alsa, _) => &[0, 1, 4, 5, 2, 3],
        };
        order.get(channel).copied().unwrap_or(channel)
    }
}

/// A local output as it is used, in [`SinkInfo::local`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LocalOutput {
    /// Classic Bluetooth or LE Audio.
    pub bluetooth: bool,
    /// It is played over LE Audio, where the system tells.
    pub le_audio: bool,
    pub use_as: OutputUse,
    /// The latency the user set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
    /// The latency assumed before the device has reported one.
    pub expected_latency_ms: u32,
    /// How many speakers it has, as far as the system tells; at least the
    /// channels it opens with by default. A Linux sound server takes many more
    /// channels than that and folds them down.
    pub speaker_channels: usize,
    pub channel_order: ChannelOrder,
}

impl LocalOutput {
    /// A wired device, before anything was chosen for it.
    pub(super) fn wired(speaker_channels: usize, channel_order: ChannelOrder) -> Self {
        Self {
            bluetooth: false,
            le_audio: false,
            use_as: OutputUse::Speakers,
            latency_ms: None,
            expected_latency_ms: 0,
            speaker_channels,
            channel_order,
        }
    }

    /// Its latency is known not to be what the device reports.
    pub fn corrects_latency(&self) -> bool {
        self.bluetooth || self.latency_ms.is_some()
    }

    /// Time from handing it audio until it is heard, when the device says
    /// `reported_ns`.
    pub fn latency_ns(&self, reported_ns: u64) -> u64 {
        let (plausible, usual_ms) = match self.le_audio {
            true => (PLAUSIBLE_LE_AUDIO_NS, DEFAULT_LE_AUDIO_LATENCY_MS),
            false => (PLAUSIBLE_BLUETOOTH_NS, DEFAULT_BLUETOOTH_LATENCY_MS),
        };
        match self.latency_ms {
            Some(ms) => u64::from(ms) * 1_000_000,
            None if self.bluetooth && reported_ns < plausible => u64::from(usual_ms) * 1_000_000,
            None => reported_ns,
        }
    }
}

fn settings() -> &'static Mutex<BTreeMap<String, OutputSettings>> {
    static SETTINGS: OnceLock<Mutex<BTreeMap<String, OutputSettings>>> = OnceLock::new();
    SETTINGS.get_or_init(Default::default)
}

/// What was chosen for a sink id, whether or not the sink is there.
pub fn output_settings(id: &str) -> OutputSettings {
    settings()
        .lock()
        .ok()
        .and_then(|s| s.get(id).copied())
        .unwrap_or_default()
}

/// Choose how a local output is used, whether or not it is there. An open
/// sink keeps what it was opened with. Returns what was chosen before.
///
/// Only the values are checked here; [`super::check_output_settings`] also
/// looks at the device.
pub fn set_output_settings(id: &str, chosen: OutputSettings) -> Result<OutputSettings, SinkError> {
    let refuse = |reason: String| SinkError::Settings {
        id: id.to_string(),
        reason,
    };
    if !super::is_local(id) {
        return Err(refuse("only outputs of this computer have these".into()));
    }
    if chosen.latency_ms.is_some_and(|ms| ms > MAX_LATENCY_MS) {
        return Err(refuse(format!("latency_ms is at most {MAX_LATENCY_MS}")));
    }
    let mut all = settings()
        .lock()
        .map_err(|_| refuse("settings lock poisoned".into()))?;
    let old = if chosen == OutputSettings::default() {
        all.remove(id)
    } else {
        all.insert(id.to_string(), chosen)
    };
    Ok(old.unwrap_or_default())
}

/// Describe a device the way it is used with `chosen`.
pub(super) fn used_with(mut info: SinkInfo, link: Link, chosen: OutputSettings) -> SinkInfo {
    let bluetooth = chosen.bluetooth.unwrap_or(link != Link::Wired);
    let use_as = chosen.use_as.unwrap_or(if bluetooth {
        OutputUse::StereoZone
    } else {
        OutputUse::Speakers
    });
    let channels = match use_as {
        OutputUse::Speakers => None,
        OutputUse::StereoZone => Some(2),
        OutputUse::OneSpeaker => Some(1),
    };
    if let Some(channels) = channels {
        info.channels = channels;
        info.capabilities.max_channels = channels;
    }
    let (speaker_channels, channel_order) = match (info.local, channels) {
        (Some(l), None) => (l.speaker_channels, l.channel_order),
        _ => (info.capabilities.max_channels, ChannelOrder::Wave),
    };
    info.capabilities.stereo_zone = use_as == OutputUse::StereoZone;
    info.capabilities.discrete_channels = use_as != OutputUse::StereoZone;
    let mut local = LocalOutput {
        bluetooth,
        le_audio: bluetooth && link == Link::LeAudio,
        use_as,
        latency_ms: chosen.latency_ms,
        expected_latency_ms: 0,
        speaker_channels,
        channel_order,
    };
    local.expected_latency_ms = (local.latency_ns(0) / 1_000_000) as u32;
    info.local = Some(local);
    info
}

/// [`used_with`] what was chosen for this sink.
pub(super) fn as_used(info: SinkInfo, link: Link) -> SinkInfo {
    let chosen = output_settings(&info.id);
    used_with(info, link, chosen)
}

/// Make an open device sink look like `info`: with the channels of its use,
/// which are fitted to the device's as they are written.
pub(super) fn fit(mut sink: RingSink, info: SinkInfo) -> Box<dyn SpeakerSink> {
    let wired = info
        .local
        .is_none_or(|l| l.use_as == OutputUse::Speakers || sink.info.channels == info.channels);
    if wired {
        // Opened as wide as the routes need.
        let channels = sink.info.channels;
        sink.info = SinkInfo { channels, ..info };
        return Box::new(sink);
    }
    let scratch = vec![0.0; FIT_FRAMES * sink.info.channels];
    Box::new(FittedSink {
        inner: sink,
        info,
        scratch,
    })
}

const FIT_FRAMES: usize = 1024;

/// One or two channels on a device with another count: a single channel plays
/// on all of the device's; of two, a mono device plays the mean and a wider
/// one the first two.
struct FittedSink {
    inner: RingSink,
    info: SinkInfo,
    scratch: Vec<f32>,
}

impl SpeakerSink for FittedSink {
    fn info(&self) -> &SinkInfo {
        &self.info
    }
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }
    fn shared(&self) -> &Arc<SinkShared> {
        self.inner.shared()
    }
    fn queued_frames(&self) -> usize {
        self.inner.queued_frames()
    }
    fn free_frames(&self) -> usize {
        self.inner.free_frames()
    }
    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        let from = self.info.channels;
        let to = self.inner.channels();
        let mut written = 0;
        for part in samples.chunks(FIT_FRAMES * from) {
            let frames = part.len() / from;
            let out = &mut self.scratch[..frames * to];
            fit_frames(part, from, out, to);
            let n = self.inner.write_interleaved(out);
            written += n;
            if n < frames {
                break;
            }
        }
        written
    }
}

fn fit_frames(input: &[f32], from: usize, out: &mut [f32], to: usize) {
    for (frame, out) in input.chunks_exact(from).zip(out.chunks_exact_mut(to)) {
        match (frame, &mut *out) {
            ([x], out) => out.fill(*x),
            ([l, r], [mono]) => *mono = 0.5 * (l + r),
            (frame, out) => {
                for (i, o) in out.iter_mut().enumerate() {
                    *o = frame.get(i).copied().unwrap_or(0.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{null, open_sink, open_sink_with_channels, probe_sink};
    use super::*;

    fn choose(id: &str, use_as: Option<OutputUse>, bluetooth: Option<bool>) {
        let chosen = OutputSettings {
            bluetooth,
            use_as,
            latency_ms: None,
        };
        set_output_settings(id, chosen).unwrap();
    }

    #[test]
    fn test_names() {
        for name in OutputUse::NAMES {
            assert_eq!(OutputUse::from_name(name).unwrap().name(), name);
        }
        assert_eq!(OutputUse::from_name("surround"), None);
    }

    #[test]
    fn test_a_wired_device_is_speakers() {
        let info = as_used(null::device(null::Output::plain(8)), Link::Wired);
        assert!(info.capabilities.discrete_channels && !info.capabilities.stereo_zone);
        assert_eq!((info.channels, info.capabilities.max_channels), (8, 8));
        let local = info.local.unwrap();
        assert!(!local.bluetooth && !local.corrects_latency());
        assert_eq!(local.latency_ns(12_000_000), 12_000_000);
    }

    #[test]
    fn test_alsa_has_the_surrounds_before_the_centre() {
        let order = |order: ChannelOrder, n| -> Vec<usize> {
            (0..n).map(|c| order.device_channel(c, n)).collect()
        };
        assert_eq!(order(ChannelOrder::Alsa, 2), [0, 1]);
        assert_eq!(order(ChannelOrder::Alsa, 4), [0, 1, 2, 3]);
        assert_eq!(order(ChannelOrder::Alsa, 5), [0, 1, 4, 2, 3]);
        assert_eq!(order(ChannelOrder::Alsa, 6), [0, 1, 4, 5, 2, 3]);
        assert_eq!(order(ChannelOrder::Alsa, 7), [0, 1, 4, 5, 6, 2, 3]);
        assert_eq!(order(ChannelOrder::Alsa, 8), [0, 1, 4, 5, 2, 3, 6, 7]);
        assert_eq!(order(ChannelOrder::Wave, 8), [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn test_bluetooth_is_a_stereo_zone_and_late_by_default() {
        let info = used_with(
            null::device(null::Output::plain(2)),
            Link::Classic,
            OutputSettings::default(),
        );
        assert!(info.capabilities.stereo_zone && !info.capabilities.discrete_channels);
        let local = info.local.unwrap();
        assert_eq!(local.use_as, OutputUse::StereoZone);
        assert_eq!(local.expected_latency_ms, DEFAULT_BLUETOOTH_LATENCY_MS);
        // A device that only counts its buffers leaves the radio out...
        assert_eq!(local.latency_ns(15_000_000), 200_000_000);
        // ...one that says something plausible is believed...
        assert_eq!(local.latency_ns(170_000_000), 170_000_000);
        // ...and the user knows best.
        let set = LocalOutput {
            latency_ms: Some(120),
            ..local
        };
        assert_eq!(set.latency_ns(170_000_000), 120_000_000);
    }

    #[test]
    fn test_the_user_can_overrule_the_detection() {
        let chosen = OutputSettings {
            bluetooth: Some(false),
            ..Default::default()
        };
        let info = used_with(null::device(null::Output::plain(2)), Link::LeAudio, chosen);
        let local = info.local.unwrap();
        assert_eq!(local.use_as, OutputUse::Speakers);
        assert!(!local.le_audio);
    }

    #[test]
    fn test_le_audio_is_a_stereo_zone_and_less_late() {
        let of = |link| {
            let device = null::device(null::Output::plain(2));
            used_with(device, link, OutputSettings::default())
        };
        let local = of(Link::LeAudio).local.unwrap();
        assert!(local.bluetooth && local.le_audio);
        assert_eq!(local.use_as, OutputUse::StereoZone);
        assert_eq!(local.expected_latency_ms, DEFAULT_LE_AUDIO_LATENCY_MS);
        // What would be too little for classic Bluetooth can be true here.
        assert_eq!(local.latency_ns(60_000_000), 60_000_000);
        assert_eq!(local.latency_ns(15_000_000), 100_000_000);
        assert!(!of(Link::Classic).local.unwrap().le_audio);
    }

    #[test]
    fn test_settings_are_for_local_outputs_and_in_range() {
        let ok = OutputSettings::default();
        assert!(set_output_settings("snapcast:x", ok).is_err());
        assert!(set_output_settings("cpal:not there", ok).is_ok());
        let long = OutputSettings {
            latency_ms: Some(MAX_LATENCY_MS + 1),
            ..ok
        };
        assert!(set_output_settings("null:41", long).is_err());
        assert_eq!(output_settings("null:41"), ok);
    }

    #[test]
    fn test_one_speaker_plays_on_every_channel() {
        choose("null:42", Some(OutputUse::OneSpeaker), Some(true));
        let info = probe_sink("null:42").unwrap();
        assert_eq!(info.capabilities.max_channels, 1);
        assert!(info.capabilities.discrete_channels && !info.capabilities.stereo_zone);
        assert!(open_sink_with_channels("null:42", 48_000, 2).is_err());
        let mut sink = open_sink("null:42", 48_000).unwrap();
        assert_eq!(sink.channels(), 1);
        let free = sink.free_frames();
        assert_eq!(sink.write_interleaved(&vec![0.5; 3000]), 3000);
        assert_eq!(sink.queued_frames(), 3000);
        // As much as fits, in whole frames.
        assert_eq!(sink.write_interleaved(&vec![0.5; free]), free - 3000);
        choose("null:42", None, None);
        assert_eq!(probe_sink("null:42").unwrap().channels, 42);
    }

    #[test]
    fn test_frames_fit_the_device() {
        let mut out = [9.0; 4];
        fit_frames(&[1.0, 2.0], 1, &mut out, 2);
        assert_eq!(out, [1.0, 1.0, 2.0, 2.0]);
        let mut out = [9.0; 2];
        fit_frames(&[1.0, 0.5, 0.0, -1.0], 2, &mut out, 1);
        assert_eq!(out, [0.75, -0.5]);
        let mut out = [9.0; 4];
        fit_frames(&[1.0, 0.5], 2, &mut out, 4);
        assert_eq!(out, [1.0, 0.5, 0.0, 0.0]);
    }
}
