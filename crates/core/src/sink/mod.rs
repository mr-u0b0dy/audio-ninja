// SPDX-License-Identifier: Apache-2.0

//! Speaker sinks: where rendered audio leaves the engine.
//!
//! A sink takes interleaved `f32` frames through a lock-free SPSC ring. The
//! consuming side (a device callback or a pacing thread) never locks,
//! allocates or logs; it reports progress through atomics in [`SinkShared`].
//!
//! Sinks are named by stable ids:
//!
//! | id | sink |
//! |---|---|
//! | `null` | discards 2 channels at real-time pace |
//! | `null:<n>` | discards `n` channels (1–64) at real-time pace |
//! | `null:<n>:alsa` | like a surround output on Linux, for tests: `n` channels in ALSA's order ([`ChannelOrder`]), stereo until more are needed |
//! | `null:<n>:late` | like an output that has to wake up first, for tests: `n` channels, and a second after it was opened before it plays |
//! | `null:<n>:leaves` | like headphones that are unplugged soon after they were opened, for tests |
//! | `cpal:<device name>` | a local audio device (`audio-backends` feature); a Bluetooth one is a stereo zone ([`OutputUse`]) |
//! | `bluetooth:<address>` | a Bluetooth speaker of the Linux sound server, classic or LE Audio, a stereo zone unless chosen otherwise |
//! | `snapcast:<client id>` | one channel on a Snapcast client ([`snapcast`]) |
//! | `rtp:<speaker id>` | an Audio Ninja network speaker: one channel, or the mix it asks for ([`rtp`]) |
//! | `sendspin:<client id>` | one channel on a Sendspin player ([`sendspin`]) |
//! | `aes67` | the AES67 stream, one channel per stream channel ([`aes67`]) |
//! | `http:<name>` | an HTTP audio stream, a stereo zone ([`http_stream`]) |
//! | `dlna:<udn>` | a DLNA/UPnP renderer (Sonos included), a stereo zone ([`dlna`]) |
//! | `cast:<id>` | a Google Cast device or speaker group, a stereo zone ([`cast`]) |

pub mod aes67;
#[cfg(all(target_os = "linux", feature = "audio-backends"))]
pub(crate) mod alsa_speakers;
#[cfg(feature = "audio-backends")]
pub(crate) mod bluetooth;
pub mod cast;
pub mod codec;
#[cfg(feature = "audio-backends")]
mod cpal_sink;
pub mod dlna;
pub mod http_stream;
mod local;
mod net;
mod null;
#[cfg(feature = "anc")]
pub mod overlay;
pub mod rtp;
pub mod sendspin;
pub mod snapcast;
#[cfg(all(target_os = "linux", feature = "audio-backends"))]
mod sound_server;

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;

use crate::spatial::auto_channels;
use crate::SpeakerDescriptor;

#[cfg(all(target_os = "macos", feature = "audio-backends"))]
pub(crate) use bluetooth::aggregate_devices;
pub use codec::{CodecStatus, SinkCodec};
#[cfg(feature = "audio-backends")]
pub(crate) use cpal_sink::PREFIX as LOCAL_PREFIX;
use local::Link;
pub use local::{
    output_settings, set_output_settings, ChannelOrder, LocalOutput, OutputSettings, OutputUse,
    DEFAULT_BLUETOOTH_LATENCY_MS, DEFAULT_LE_AUDIO_LATENCY_MS, MAX_LATENCY_MS,
};

/// Starts the ids of the Linux sound server's Bluetooth outputs.
pub(crate) const BLUETOOTH_PREFIX: &str = "bluetooth:";

/// Largest channel count a `null:<n>` sink accepts.
pub const MAX_NULL_CHANNELS: usize = 64;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum SinkError {
    #[error("unknown sink: {0}")]
    NotFound(String),
    #[error("cannot open sink {id}: {reason}")]
    Open { id: String, reason: String },
    #[error("cannot use this codec on {id}: {reason}")]
    Codec { id: String, reason: String },
    #[error("cannot use {id} like this: {reason}")]
    Settings { id: String, reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SinkKind {
    LocalDevice,
    Null,
    /// A Snapcast client on the network.
    Snapcast,
    /// An Audio Ninja network speaker (`audio-ninja-speaker`).
    NetworkSpeaker,
    /// A Sendspin player.
    Sendspin,
    /// The AES67 stream.
    Aes67,
    /// An HTTP audio stream that players pull.
    HttpStream,
    /// A DLNA/UPnP renderer playing its HTTP stream.
    Dlna,
    /// A Google Cast device or speaker group playing its HTTP stream.
    Cast,
}

/// What a sink can honestly carry.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SinkCapabilities {
    /// Every channel reaches its own speaker (no downmix inside the sink).
    pub discrete_channels: bool,
    pub max_channels: usize,
    pub sample_rates: Vec<u32>,
    /// The sink plays a stereo downmix of the whole layout (a *stereo
    /// zone*): speakers are not routed to it one by one.
    pub stereo_zone: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SinkInfo {
    pub id: String,
    pub name: String,
    pub kind: SinkKind,
    /// Channels the sink opens with by default. Routes may use up to
    /// `capabilities.max_channels`; the sink then opens wider.
    pub channels: usize,
    pub capabilities: SinkCapabilities,
    /// Sinks in the same domain share a clock and cannot drift apart.
    pub clock_domain: String,
    pub is_default: bool,
    /// The codec it is sent, for sinks where that can be chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<CodecStatus>,
    /// How an output of this computer is used: Bluetooth or wired, speakers,
    /// a stereo zone or one speaker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<LocalOutput>,
}

impl SinkInfo {
    /// The channels it plays `speakers` speakers on that share it without
    /// routes: one each, as far as it has speakers of its own.
    pub fn channels_for(&self, speakers: usize) -> usize {
        match self.local {
            Some(l) => speakers.min(l.speaker_channels).max(self.channels),
            None => self.channels,
        }
    }

    /// Its channel for each of `channels` in the order used everywhere else.
    pub fn device_channels(&self, channels: usize) -> Vec<usize> {
        let order = self.local.map(|l| l.channel_order).unwrap_or_default();
        let device = |c| order.device_channel(c, channels);
        (0..channels).map(device).collect()
    }

    /// The channel each of `room`'s speakers plays on when it is opened with
    /// `channels` and used without routes ([`auto_channels`]).
    pub fn auto_channels(&self, room: &[SpeakerDescriptor], channels: usize) -> Vec<Option<usize>> {
        let device = self.device_channels(channels);
        auto_channels(room, channels)
            .into_iter()
            .map(|channel| channel.and_then(|c| device.get(c).copied()))
            .collect()
    }
}

/// State shared between the engine thread and a sink's consumer.
#[derive(Default)]
pub struct SinkShared {
    /// Frames the consumer has taken (played or discarded).
    pub frames_played: AtomicU64,
    /// Times the consumer needed audio and the ring was short.
    pub underruns: AtomicU64,
    /// Frames the engine could not queue because the ring was full.
    pub overruns: AtomicU64,
    /// Errors reported by the device.
    pub device_errors: AtomicU64,
    /// Time from handing audio to the device until it is heard, as last
    /// reported by the device (0 if unknown).
    pub device_latency_ns: AtomicU64,
    /// The latest frame known to be heard at a known time: the
    /// `frames_played` count of a buffer's first frame...
    pub heard_frame: AtomicU64,
    /// ...and when it is heard, in ns since [`time_origin`] (0 if never).
    pub heard_at_ns: AtomicI64,
    /// One-off correction the consumer applies next: skip this many frames
    /// (positive) or hold back this many frames first (negative): up to
    /// four by repeating the next frame, more with silence.
    pub align_frames: AtomicI64,
    /// Set by the consumer while a long hold continues into the next buffer.
    pub hold_continues: AtomicBool,
    /// Times the consumer has asked for audio, if only for silence.
    pub asked: AtomicU64,
    /// Consume audio only while set.
    pub running: AtomicBool,
    /// When `running` was last set, in ns since [`time_origin`] (0 if
    /// never). Lets a consumer that wakes late start its run on time.
    pub running_since_ns: AtomicI64,
    /// Engine request: discard everything queued. Cleared by the consumer.
    pub flush: AtomicBool,
    /// Engine hint: the stream is ending, so an empty ring is not an underrun.
    pub draining: AtomicBool,
}

impl SinkShared {
    /// Ask the consumer to drop queued audio and wait until it has.
    /// Returns false if the consumer did not respond in time.
    pub fn flush_and_wait(&self, timeout: Duration) -> bool {
        self.flush.store(true, Ordering::Release);
        let deadline = Instant::now() + timeout;
        while self.flush.load(Ordering::Acquire) {
            if Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }
}

/// A destination for rendered audio.
pub trait SpeakerSink: Send {
    fn info(&self) -> &SinkInfo;
    fn sample_rate(&self) -> u32;
    fn shared(&self) -> &Arc<SinkShared>;
    /// Frames queued and not yet consumed.
    fn queued_frames(&self) -> usize;
    /// Frames that can be written without blocking.
    fn free_frames(&self) -> usize;
    /// Queue interleaved frames, `channels()` samples each. Never blocks;
    /// returns the number of whole frames accepted.
    fn write_interleaved(&mut self, samples: &[f32]) -> usize;

    /// Queue frames whose first frame must be heard at `pts_ns` on the
    /// engine clock. Local sinks play as soon as they can and ignore it;
    /// network sinks schedule playback by it.
    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        let _ = pts_ns;
        self.write_interleaved(samples)
    }

    /// Audio must be written this long before it is due, so it reaches
    /// the speaker in time. 0 for local sinks; network sinks send ahead.
    fn lead_ns(&self) -> i64 {
        0
    }

    /// Nothing follows what was written: send anything held back to fill a
    /// packet.
    fn end_of_stream(&mut self) {}

    fn id(&self) -> &str {
        &self.info().id
    }
    fn channels(&self) -> usize {
        self.info().channels
    }

    /// Where anti-noise gets in, for a wired output of this computer.
    #[cfg(feature = "anc")]
    fn overlay(&self) -> Option<Arc<overlay::Overlay>> {
        None
    }
}

/// Every sink is a ring feeding a backend; the backend is kept alive here.
pub(crate) struct RingSink {
    info: SinkInfo,
    sample_rate: u32,
    producer: rtrb::Producer<f32>,
    shared: Arc<SinkShared>,
    #[cfg(feature = "anc")]
    overlay: Option<Arc<overlay::Overlay>>,
    _backend: Box<dyn Send>,
}

impl SpeakerSink for RingSink {
    fn info(&self) -> &SinkInfo {
        &self.info
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn shared(&self) -> &Arc<SinkShared> {
        &self.shared
    }
    fn queued_frames(&self) -> usize {
        let cap = self.producer.buffer().capacity();
        (cap - self.producer.slots()) / self.info.channels
    }
    fn free_frames(&self) -> usize {
        self.producer.slots() / self.info.channels
    }
    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        let ch = self.info.channels;
        let frames = (samples.len() / ch).min(self.free_frames());
        let n = frames * ch;
        if let Ok(mut chunk) = self.producer.write_chunk(n) {
            let (a, b) = chunk.as_mut_slices();
            a.copy_from_slice(&samples[..a.len()]);
            b.copy_from_slice(&samples[a.len()..n]);
            chunk.commit_all();
        }
        frames
    }
    #[cfg(feature = "anc")]
    fn overlay(&self) -> Option<Arc<overlay::Overlay>> {
        self.overlay.clone()
    }
}

/// About 500 ms of audio.
pub(crate) fn ring_capacity(sample_rate: u32, channels: usize) -> usize {
    (sample_rate as usize / 2).max(4096) * channels
}

/// Copy whole frames from the ring into `out`, zero-filling the rest.
/// Real-time safe: no allocation, locking or logging.
/// The reference instant for [`SinkShared::heard_at_ns`].
pub fn time_origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

/// A moment as [`SinkShared::heard_at_ns`] has it.
#[cfg(feature = "anc")]
pub(crate) fn since_origin_ns(at: Instant) -> i64 {
    at.saturating_duration_since(time_origin()).as_nanos() as i64
}

/// Fill `out` from the ring. `heard_at`, when known, is when `out[0]` will
/// be heard; it is recorded with the frame it belongs to.
pub(crate) fn consume_into(
    consumer: &mut rtrb::Consumer<f32>,
    shared: &SinkShared,
    out: &mut [f32],
    channels: usize,
    heard_at: Option<Instant>,
) {
    consume_into_counting(consumer, shared, out, channels, heard_at, true);
}

/// [`consume_into`], counting a short ring as an underrun only if
/// `count_underrun`.
pub(crate) fn consume_into_counting(
    consumer: &mut rtrb::Consumer<f32>,
    shared: &SinkShared,
    out: &mut [f32],
    channels: usize,
    heard_at: Option<Instant>,
    count_underrun: bool,
) {
    shared.asked.fetch_add(1, Ordering::Release);
    if shared.flush.load(Ordering::Acquire) {
        let n = consumer.slots();
        if let Ok(chunk) = consumer.read_chunk(n) {
            chunk.commit_all();
        }
        shared.flush.store(false, Ordering::Release);
    }

    if !shared.running.load(Ordering::Acquire) {
        out.fill(0.0);
        return;
    }

    let want = out.len() - out.len() % channels;

    // A one-off alignment: drop frames to catch up, or hold back with silence.
    let mut lead = 0;
    let align = shared.align_frames.swap(0, Ordering::AcqRel);
    let continuing = shared.hold_continues.swap(false, Ordering::AcqRel);
    if align > 0 {
        let skip = (align as usize * channels).min(consumer.slots());
        let skip = skip - skip % channels;
        if let Ok(chunk) = consumer.read_chunk(skip) {
            chunk.commit_all();
        }
        shared
            .frames_played
            .fetch_add((skip / channels) as u64, Ordering::Relaxed);
    } else if align < 0 {
        lead = ((-align) as usize * channels).min(want);
        let rest = (-align) - (lead / channels) as i64;
        if rest > 0 {
            shared.align_frames.fetch_sub(rest, Ordering::AcqRel);
            shared.hold_continues.store(true, Ordering::Release);
        }
    }
    // A short hold (a drift slip) repeats the next frame, which is
    // inaudible; a long one is silence.
    let repeat = lead > 0
        && channels <= 64
        && !continuing
        && -align <= SLIP_REPEAT_MAX as i64
        && consumer.slots() >= channels;
    match consumer.read_chunk(channels) {
        Ok(chunk) if repeat => {
            let (a, b) = chunk.as_slices();
            let mut frame = [0.0f32; 64];
            let frame = &mut frame[..channels.min(64)];
            for (i, v) in frame.iter_mut().enumerate() {
                *v = if i < a.len() { a[i] } else { b[i - a.len()] };
            }
            // Not committed: the frame is still played after the hold.
            for f in out[..lead].chunks_mut(channels) {
                f.copy_from_slice(&frame[..f.len()]);
            }
        }
        _ => out[..lead].fill(0.0),
    }

    let take = consumer.slots().min(want - lead);
    let take = take - take % channels;
    if take > 0 {
        if let Ok(chunk) = consumer.read_chunk(take) {
            let (a, b) = chunk.as_slices();
            out[lead..lead + a.len()].copy_from_slice(a);
            out[lead + a.len()..lead + a.len() + b.len()].copy_from_slice(b);
            chunk.commit_all();
        }
    }
    out[lead + take..].fill(0.0);

    // Mark when the first frame of this buffer is heard; skipped when the
    // buffer starts with alignment silence.
    if let (Some(at), true, 0) = (heard_at, take > 0, lead) {
        let frame = shared.frames_played.load(Ordering::Relaxed);
        let ns = at.saturating_duration_since(time_origin()).as_nanos() as i64;
        shared.heard_frame.store(frame, Ordering::Relaxed);
        shared.heard_at_ns.store(ns.max(1), Ordering::Release);
    }

    if count_underrun && lead + take < want && !shared.draining.load(Ordering::Acquire) {
        shared.underruns.fetch_add(1, Ordering::Relaxed);
    }
    shared
        .frames_played
        .fetch_add((take / channels) as u64, Ordering::Relaxed);
}

/// Holds of at most this many frames repeat the next frame instead of
/// inserting silence.
const SLIP_REPEAT_MAX: usize = 4;

/// Parse `null`, `null:<n>` and the ones for tests.
fn null_output(id: &str) -> Option<Result<null::Output, SinkError>> {
    if id == "null" {
        return Some(Ok(null::Output::plain(2)));
    }
    let n = id.strip_prefix("null:")?;
    let (n, like) = match n.split_once(':') {
        None => (n, null::Like::Plain),
        Some((n, "alsa")) => (n, null::Like::Alsa),
        Some((n, "late")) => (n, null::Like::Late),
        Some((n, "leaves")) => (n, null::Like::Leaves),
        Some(_) => (id, null::Like::Plain), // no number
    };
    Some(match n.parse::<usize>() {
        Ok(n) if (1..=MAX_NULL_CHANNELS).contains(&n) => Ok(null::Output { channels: n, like }),
        _ => Err(SinkError::NotFound(format!(
            "{id} (null sinks take 1-{MAX_NULL_CHANNELS} channels)"
        ))),
    })
}

/// An output of this computer, whether or not it is there.
pub fn is_local(id: &str) -> bool {
    id.starts_with("cpal:")
        || id.starts_with(BLUETOOTH_PREFIX)
        || matches!(null_output(id), Some(Ok(_)))
}

/// A local output as it would be used with `chosen`, if that is possible.
/// The device has to be there.
pub fn check_output_settings(id: &str, chosen: OutputSettings) -> Result<SinkInfo, SinkError> {
    let (device, link) = local_device(id)?;
    let wide = device.channels;
    let info = local::used_with(device, link, chosen);
    let refuse = |reason: String| {
        Err(SinkError::Settings {
            id: id.to_string(),
            reason,
        })
    };
    match info.local {
        Some(l) if l.use_as == OutputUse::StereoZone && !l.bluetooth && wide > 2 => refuse(
            format!("it has {wide} channels; a stereo zone is for outputs with two"),
        ),
        Some(l) if l.use_as == OutputUse::OneSpeaker && !l.bluetooth => refuse(
            "only a Bluetooth output can be one speaker; wire a speaker to a channel of it instead"
                .into(),
        ),
        _ => Ok(info),
    }
}

/// A local device as it is, whatever was chosen for it, and how the system says
/// it is connected.
fn local_device(id: &str) -> Result<(SinkInfo, Link), SinkError> {
    if let Some(output) = null_output(id) {
        return Ok((null::device(output?), Link::Wired));
    }
    #[cfg(feature = "audio-backends")]
    if id.starts_with(cpal_sink::PREFIX) {
        return cpal_sink::device(id);
    }
    #[cfg(all(target_os = "linux", feature = "audio-backends"))]
    if id.starts_with(BLUETOOTH_PREFIX) {
        return sound_server::device(id);
    }
    if is_local(id) {
        return Err(SinkError::NotFound(id.to_string()));
    }
    Err(SinkError::Settings {
        id: id.to_string(),
        reason: "only outputs of this computer have these".into(),
    })
}

/// All sinks that can be opened now. Device sinks need `audio-backends`.
pub fn list_sinks() -> Vec<SinkInfo> {
    #[allow(unused_mut)] // extended only with `audio-backends`
    let mut sinks = vec![
        null::info(null::Output::plain(2)),
        null::info(null::Output::plain(8)),
    ];
    #[cfg(feature = "audio-backends")]
    sinks.extend(cpal_sink::list());
    #[cfg(all(target_os = "linux", feature = "audio-backends"))]
    sinks.extend(sound_server::list());
    if let Some(server) = snapcast::installed() {
        sinks.extend(server.clients());
    }
    if let Some(server) = rtp::installed() {
        sinks.extend(server.speakers());
    }
    if let Some(server) = sendspin::installed() {
        sinks.extend(server.players());
    }
    if let Some(stream) = aes67::installed() {
        sinks.push(stream.probe());
    }
    if let Some(hub) = http_stream::installed() {
        sinks.extend(hub.sinks());
    }
    if let Some(server) = dlna::installed() {
        sinks.extend(server.renderers());
    }
    if let Some(server) = cast::installed() {
        sinks.extend(server.devices());
    }
    sinks
}

/// The renderer in a `dlna:<udn>` sink id, with the server it belongs to.
fn dlna_renderer(id: &str) -> Option<Result<(&'static Arc<dlna::DlnaServer>, &str), SinkError>> {
    let udn = id.strip_prefix(dlna::PREFIX)?;
    Some(match dlna::installed() {
        _ if !dlna::valid_udn(udn) => Err(SinkError::NotFound(id.to_string())),
        Some(server) => Ok((server, udn)),
        None => Err(SinkError::NotFound(format!(
            "{id} (DLNA renderers are off in this process)"
        ))),
    })
}

/// The device in a `cast:<id>` sink id, with the server it belongs to.
fn cast_device(id: &str) -> Option<Result<(&'static Arc<cast::CastServer>, &str), SinkError>> {
    let device = id.strip_prefix(cast::PREFIX)?;
    Some(match cast::installed() {
        _ if !cast::valid_id(device) => Err(SinkError::NotFound(id.to_string())),
        Some(server) => Ok((server, device)),
        None => Err(SinkError::NotFound(format!(
            "{id} (Google Cast is off in this process)"
        ))),
    })
}

/// The HTTP stream for an `http:<name>` sink id.
fn http_stream_for(id: &str) -> Option<Result<Arc<http_stream::Stream>, SinkError>> {
    let name = id.strip_prefix(http_stream::PREFIX)?;
    Some(match http_stream::installed() {
        _ if !http_stream::valid_name(name) => Err(SinkError::NotFound(id.to_string())),
        Some(hub) => hub
            .get(id)
            .ok_or_else(|| SinkError::NotFound(format!("{id} (no such HTTP stream)"))),
        None => Err(SinkError::NotFound(format!(
            "{id} (HTTP streams are off in this process)"
        ))),
    })
}

/// The AES67 stream, for the `aes67` sink id.
fn aes67_stream(id: &str) -> Option<Result<&'static Arc<aes67::Aes67Stream>, SinkError>> {
    (id == aes67::ID).then(|| {
        aes67::installed().ok_or_else(|| {
            SinkError::NotFound(format!(
                "{id} (the AES67 stream is off; start the daemon with --aes67-dest)"
            ))
        })
    })
}

/// The player id in a `sendspin:<id>` sink id, with the server it belongs to.
fn sendspin_player(
    id: &str,
) -> Option<Result<(&'static sendspin::SendspinServer, &str), SinkError>> {
    let player = id.strip_prefix(sendspin::PREFIX)?;
    Some(match sendspin::installed() {
        _ if sendspin::proto::key_from_b64url(player).is_none() => {
            Err(SinkError::NotFound(id.to_string()))
        }
        Some(server) => Ok((server.as_ref(), player)),
        None => Err(SinkError::NotFound(format!(
            "{id} (the Sendspin server is off; start the daemon with --sendspin-port)"
        ))),
    })
}

/// The speaker id in an `rtp:<id>` sink id, with the server it belongs to.
fn rtp_speaker(id: &str) -> Option<Result<(&'static rtp::RtpServer, &str), SinkError>> {
    let speaker = id.strip_prefix(rtp::PREFIX)?;
    Some(match rtp::installed() {
        _ if !crate::speaker_proto::valid_id(speaker) => Err(SinkError::NotFound(id.to_string())),
        Some(server) => Ok((server.as_ref(), speaker)),
        None => Err(SinkError::NotFound(format!(
            "{id} (network speakers are off; start the daemon with --speaker-port)"
        ))),
    })
}

/// The Snapcast client id in a `snapcast:<id>` sink id, with the server it
/// belongs to.
fn snapcast_client(
    id: &str,
) -> Option<Result<(&'static snapcast::SnapcastServer, &str), SinkError>> {
    let client = id.strip_prefix(snapcast::PREFIX)?;
    Some(match snapcast::installed() {
        _ if client.is_empty() => Err(SinkError::NotFound(id.to_string())),
        Some(server) => Ok((server.as_ref(), client)),
        None => Err(SinkError::NotFound(format!(
            "{id} (the Snapcast server is off; start the daemon with --snapcast-port)"
        ))),
    })
}

/// The id of the system's default audio device, if there is one.
pub fn default_sink_id() -> Option<String> {
    #[cfg(feature = "audio-backends")]
    {
        cpal_sink::default_id()
    }
    #[cfg(not(feature = "audio-backends"))]
    {
        None
    }
}

/// Choose the codec of a network speaker or Snapcast client, connected or
/// not. An open sink changes over with the next audio it sends.
pub fn set_codec(id: &str, codec: SinkCodec) -> Result<CodecStatus, SinkError> {
    let refused = |takes: &[SinkCodec]| SinkError::Codec {
        id: id.to_string(),
        reason: format!(
            "it takes {}, not {codec}",
            takes
                .iter()
                .map(|c| c.name())
                .collect::<Vec<_>>()
                .join(" or ")
        ),
    };
    if let Some(speaker) = rtp_speaker(id) {
        let (server, speaker) = speaker?;
        if !rtp::CODECS.contains(&codec) {
            return Err(refused(&rtp::CODECS));
        }
        return Ok(server.set_codec(speaker, codec));
    }
    if let Some(client) = snapcast_client(id) {
        let (server, client) = client?;
        if !snapcast::CODECS.contains(&codec) {
            return Err(refused(&snapcast::CODECS));
        }
        return Ok(server.set_codec(client, codec));
    }
    probe_sink(id)?;
    Err(SinkError::Codec {
        id: id.to_string(),
        reason: "only network speakers and Snapcast clients have one to choose".into(),
    })
}

/// Describe what speakers can be wired to on a sink. A network speaker that
/// asks for a mix at the moment still has the one channel its route uses once
/// it stops asking.
pub fn probe_wired(id: &str) -> Result<SinkInfo, SinkError> {
    match rtp_speaker(id) {
        Some(speaker) => speaker.map(|(server, speaker)| server.probe_wired(speaker)),
        None => probe_sink(id),
    }
}

/// Describe a sink without opening it.
pub fn probe_sink(id: &str) -> Result<SinkInfo, SinkError> {
    if let Some(output) = null_output(id) {
        return Ok(null::info(output?));
    }
    if let Some(client) = snapcast_client(id) {
        let (server, client) = client?;
        return Ok(server.probe(client));
    }
    if let Some(speaker) = rtp_speaker(id) {
        let (server, speaker) = speaker?;
        return Ok(server.probe(speaker));
    }
    if let Some(player) = sendspin_player(id) {
        let (server, player) = player?;
        return Ok(server.probe(player));
    }
    if let Some(stream) = aes67_stream(id) {
        return Ok(stream?.probe());
    }
    if let Some(stream) = http_stream_for(id) {
        return Ok(stream?.probe());
    }
    if let Some(renderer) = dlna_renderer(id) {
        let (server, udn) = renderer?;
        return server.probe(udn);
    }
    if let Some(device) = cast_device(id) {
        let (server, device) = device?;
        return server.probe(device);
    }
    #[cfg(feature = "audio-backends")]
    if id.starts_with(cpal_sink::PREFIX) {
        return cpal_sink::list()
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| SinkError::NotFound(id.to_string()));
    }
    #[cfg(all(target_os = "linux", feature = "audio-backends"))]
    if id.starts_with(BLUETOOTH_PREFIX) {
        let (device, link) = sound_server::device(id)?;
        return Ok(local::as_used(device, link));
    }
    Err(SinkError::NotFound(id.to_string()))
}

/// Open a sink at `sample_rate` with its default channel count. It starts
/// halted (`running` false).
pub fn open_sink(id: &str, sample_rate: u32) -> Result<Box<dyn SpeakerSink>, SinkError> {
    open_sink_with_channels(id, sample_rate, 0)
}

/// Open a sink for `speakers` speakers that share its channels: as wide as they
/// need and as it has speakers of its own ([`LocalOutput::speaker_channels`]).
/// Sinks that are not outputs of this computer have one width.
pub fn open_sink_for_speakers(
    id: &str,
    sample_rate: u32,
    speakers: usize,
) -> Result<Box<dyn SpeakerSink>, SinkError> {
    if let Some(output) = null_output(id) {
        let width = null::info(output?).channels_for(speakers);
        return open_sink_with_channels(id, sample_rate, width);
    }
    #[cfg(feature = "audio-backends")]
    if id.starts_with(cpal_sink::PREFIX) {
        return cpal_sink::open_for_speakers(id, sample_rate, speakers);
    }
    open_sink(id, sample_rate)
}

/// Open a sink with at least `min_channels` channels, up to
/// `capabilities.max_channels`. Devices whose default is stereo (HDMI, many
/// interfaces) are opened wider when routes need more channels.
pub fn open_sink_with_channels(
    id: &str,
    sample_rate: u32,
    min_channels: usize,
) -> Result<Box<dyn SpeakerSink>, SinkError> {
    if let Some(output) = null_output(id) {
        let output = output?;
        let info = null::info(output);
        too_few_channels(&info, min_channels)?;
        let sink = null::open(output, min_channels, sample_rate);
        return Ok(local::fit(sink, info));
    }
    if let Some(client) = snapcast_client(id) {
        let (server, client) = client?;
        if min_channels > 1 {
            return Err(SinkError::Open {
                id: id.to_string(),
                reason: format!("Snapcast clients play one channel, {min_channels} needed"),
            });
        }
        return Ok(Box::new(server.open(client, sample_rate)));
    }
    if let Some(speaker) = rtp_speaker(id) {
        let (server, speaker) = speaker?;
        if min_channels > 1 {
            return Err(SinkError::Open {
                id: id.to_string(),
                reason: format!("network speakers play one channel, {min_channels} needed"),
            });
        }
        return Ok(Box::new(server.open(speaker, sample_rate)));
    }
    if let Some(player) = sendspin_player(id) {
        let (server, player) = player?;
        if min_channels > 1 {
            return Err(SinkError::Open {
                id: id.to_string(),
                reason: format!("Sendspin players play one channel here, {min_channels} needed"),
            });
        }
        server
            .check_rate(player, sample_rate)
            .map_err(|reason| SinkError::Open {
                id: id.to_string(),
                reason,
            })?;
        return Ok(Box::new(server.open(player, sample_rate)));
    }
    if let Some(stream) = aes67_stream(id) {
        let stream = stream?;
        let have = stream.config().channels;
        if min_channels > have {
            return Err(SinkError::Open {
                id: id.to_string(),
                reason: format!("the AES67 stream has {have} channels, {min_channels} needed"),
            });
        }
        return Ok(Box::new(stream.open(sample_rate)?));
    }
    if let Some(stream) = http_stream_for(id) {
        let stream = stream?;
        if min_channels > http_stream::CHANNELS {
            return Err(SinkError::Open {
                id: id.to_string(),
                reason: format!("HTTP streams are stereo, {min_channels} channels needed"),
            });
        }
        return Ok(Box::new(stream.open(sample_rate)?));
    }
    if let Some(renderer) = dlna_renderer(id) {
        let (server, udn) = renderer?;
        if min_channels > http_stream::CHANNELS {
            return Err(SinkError::Open {
                id: id.to_string(),
                reason: format!("DLNA renderers play stereo, {min_channels} channels needed"),
            });
        }
        return Ok(Box::new(server.open(udn, sample_rate)?));
    }
    if let Some(device) = cast_device(id) {
        let (server, device) = device?;
        if min_channels > http_stream::CHANNELS {
            return Err(SinkError::Open {
                id: id.to_string(),
                reason: format!("Cast devices play stereo, {min_channels} channels needed"),
            });
        }
        return Ok(Box::new(server.open(device, sample_rate)?));
    }
    #[cfg(feature = "audio-backends")]
    if id.starts_with(cpal_sink::PREFIX) {
        return cpal_sink::open(id, sample_rate, min_channels);
    }
    #[cfg(all(target_os = "linux", feature = "audio-backends"))]
    if id.starts_with(BLUETOOTH_PREFIX) {
        return sound_server::open(id, sample_rate, min_channels);
    }
    Err(SinkError::NotFound(id.to_string()))
}

/// An error if a local output has fewer than `needed` channels.
fn too_few_channels(info: &SinkInfo, needed: usize) -> Result<(), SinkError> {
    let have = info.capabilities.max_channels;
    if needed <= have {
        return Ok(());
    }
    Err(SinkError::Open {
        id: info.id.clone(),
        reason: format!("has {have} channels, {needed} needed"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_null_ids() {
        let channels = |id| null_output(id).map(|o| o.map(|o| o.channels));
        assert_eq!(channels("null"), Some(Ok(2)));
        assert_eq!(channels("null:6"), Some(Ok(6)));
        assert_eq!(channels("null:6:alsa"), Some(Ok(6)));
        assert!(matches!(channels("null:0"), Some(Err(_))));
        assert!(matches!(channels("null:65"), Some(Err(_))));
        assert!(matches!(channels("null:x"), Some(Err(_))));
        assert_eq!(channels("cpal:x"), None);
    }

    #[test]
    fn test_snapcast_ids_need_the_server() {
        // No server is installed in unit tests.
        let err = probe_sink("snapcast:aa:bb").unwrap_err();
        assert!(err.to_string().contains("--snapcast-port"), "{err}");
        assert!(matches!(
            probe_sink("snapcast:"),
            Err(SinkError::NotFound(_))
        ));
        assert!(snapcast_client("null").is_none());
        let err = probe_sink("rtp:kitchen").unwrap_err();
        assert!(err.to_string().contains("--speaker-port"), "{err}");
        assert!(probe_sink("rtp:a/b").is_err());
        let key = "A".repeat(43);
        let err = probe_sink(&format!("sendspin:{key}")).unwrap_err();
        assert!(err.to_string().contains("--sendspin-port"), "{err}");
        assert!(probe_sink("sendspin:short").is_err());
        let err = probe_sink("aes67").unwrap_err();
        assert!(err.to_string().contains("--aes67-dest"), "{err}");
        let err = probe_sink("dlna:RINCON_1").unwrap_err();
        assert!(err.to_string().contains("DLNA"), "{err}");
        assert!(probe_sink("dlna:a/b").is_err());
        let err = probe_sink("cast:abc").unwrap_err();
        assert!(err.to_string().contains("Google Cast"), "{err}");
        assert!(probe_sink("cast:a/b").is_err());
    }

    #[test]
    fn test_write_reports_accepted_frames() {
        let mut sink = open_sink("null:2", 8000).unwrap();
        let cap = sink.free_frames();
        let block = vec![0.1f32; (cap + 100) * 2];
        assert_eq!(sink.write_interleaved(&block), cap);
        assert_eq!(sink.free_frames(), 0);
        assert_eq!(sink.queued_frames(), cap);
        // Partial frames are never written.
        assert_eq!(sink.write_interleaved(&[0.0]), 0);
    }

    /// A mono ring holding 1.0, 2.0, … and a running consumer.
    fn ring(frames: usize) -> (rtrb::Consumer<f32>, SinkShared) {
        let (mut tx, rx) = rtrb::RingBuffer::<f32>::new(frames);
        for i in 0..frames {
            tx.push((i + 1) as f32).unwrap();
        }
        let shared = SinkShared::default();
        shared.running.store(true, Ordering::Release);
        (rx, shared)
    }

    #[test]
    fn test_short_ring_not_counted_when_asked() {
        let (mut rx, shared) = ring(2);
        let mut out = [0.0f32; 4];
        consume_into_counting(&mut rx, &shared, &mut out, 1, None, false);
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
        assert_eq!(&out[..2], &[1.0, 2.0]);
        consume_into(&mut rx, &shared, &mut out, 1, None);
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn test_consume_marks_heard_frame() {
        let (mut rx, shared) = ring(16);
        let mut out = [0.0f32; 4];
        let at = time_origin() + Duration::from_millis(5);
        consume_into(&mut rx, &shared, &mut out, 1, None);
        assert_eq!(shared.heard_at_ns.load(Ordering::Acquire), 0);
        consume_into(&mut rx, &shared, &mut out, 1, Some(at));
        assert_eq!(out, [5.0, 6.0, 7.0, 8.0]);
        assert_eq!(shared.heard_frame.load(Ordering::Relaxed), 4);
        assert_eq!(shared.heard_at_ns.load(Ordering::Acquire), 5_000_000);
        assert_eq!(shared.frames_played.load(Ordering::Relaxed), 8);
    }

    #[test]
    fn test_align_skips_frames() {
        let (mut rx, shared) = ring(16);
        let mut out = [0.0f32; 4];
        shared.align_frames.store(3, Ordering::Release);
        consume_into(&mut rx, &shared, &mut out, 1, Some(Instant::now()));
        assert_eq!(out, [4.0, 5.0, 6.0, 7.0]);
        // Skipped frames count as played, so the position stays true.
        assert_eq!(shared.frames_played.load(Ordering::Relaxed), 7);
        assert_eq!(shared.heard_frame.load(Ordering::Relaxed), 3);
        assert_eq!(shared.align_frames.load(Ordering::Acquire), 0);
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn test_short_hold_repeats_the_next_frame() {
        let (mut rx, shared) = ring(16);
        let mut out = [9.0f32; 4];
        shared.align_frames.store(-1, Ordering::Release);
        consume_into(&mut rx, &shared, &mut out, 1, Some(Instant::now()));
        assert_eq!(out, [1.0, 1.0, 2.0, 3.0], "frame 1 held for one frame");
        consume_into(&mut rx, &shared, &mut out, 1, Some(Instant::now()));
        assert_eq!(out, [4.0, 5.0, 6.0, 7.0]);
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn test_align_holds_back_across_buffers() {
        let (mut rx, shared) = ring(16);
        let mut out = [9.0f32; 4];
        shared.align_frames.store(-6, Ordering::Release);
        consume_into(&mut rx, &shared, &mut out, 1, Some(Instant::now()));
        assert_eq!(out, [0.0; 4]);
        assert_eq!(shared.align_frames.load(Ordering::Acquire), -2);
        consume_into(&mut rx, &shared, &mut out, 1, Some(Instant::now()));
        assert_eq!(out, [0.0, 0.0, 1.0, 2.0]);
        // No marker while a buffer starts with alignment silence.
        assert_eq!(shared.heard_at_ns.load(Ordering::Acquire), 0);
        consume_into(&mut rx, &shared, &mut out, 1, Some(Instant::now()));
        assert_eq!(out, [3.0, 4.0, 5.0, 6.0]);
        assert_eq!(shared.heard_frame.load(Ordering::Relaxed), 2);
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    }
}
