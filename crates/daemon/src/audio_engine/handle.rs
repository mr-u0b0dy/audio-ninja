// SPDX-License-Identifier: Apache-2.0

//! The engine's public face: commands, the published snapshot, and the
//! handle the REST API uses to drive the engine thread.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use audio_ninja::artwork::Artwork;
use audio_ninja::bass::BassSettings;
use audio_ninja::clock::MonotonicClock;
use audio_ninja::decode::MediaInfo;
use audio_ninja::denoise::Cleaner;
use audio_ninja::hrtf::Ears;
use audio_ninja::listener::RenderMode;
use audio_ninja::live::{LiveInput, LiveStats};
use audio_ninja::meter::ChannelLevels;
use audio_ninja::netstream::{NetStream, NetStreamStatus};
use audio_ninja::room_noise::{Lift, Played};
use audio_ninja::router::Route;
use audio_ninja::seat::{Seat, SpeakerChange};
use audio_ninja::sink::SinkError;
use audio_ninja::tags::Tags;
use audio_ninja::{SpeakerDescriptor, SpeakerLayout};
use serde::Serialize;

use super::{EngineThread, Next, REPLY_TIMEOUT};
use crate::processing::ProcessingConfig;

/// Which sink auto routing starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputKind {
    /// The default audio device if one opens, otherwise the null sink.
    Auto,
    /// The default audio device (fails if there is none).
    Cpal,
    /// Discards audio at real-time pace. For headless machines and tests.
    Null,
}

/// Why the engine refused a request; the API maps it to a status code.
#[derive(Clone, Debug, PartialEq)]
pub enum ControlError {
    /// The named speaker or sink does not exist (404).
    NotFound(String),
    /// The request is malformed or out of range (400).
    Invalid(String),
    /// The request conflicts with the engine's state, or a device failed (409).
    Conflict(String),
}

impl std::fmt::Display for ControlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(m) | Self::Invalid(m) | Self::Conflict(m) => f.write_str(m),
        }
    }
}

impl From<SinkError> for ControlError {
    fn from(e: SinkError) -> Self {
        match e {
            SinkError::NotFound(_) => Self::NotFound(e.to_string()),
            SinkError::Open { .. } => Self::Conflict(e.to_string()),
            SinkError::Codec { .. } | SinkError::Settings { .. } => Self::Invalid(e.to_string()),
        }
    }
}

pub(super) type Reply<T> = SyncSender<Result<T, ControlError>>;

pub enum Command {
    /// A file, and the IAMF mix presentation to play from it.
    Load(PathBuf, Option<u32>, Reply<MediaInfo>),
    LoadLive(Box<LiveInput>, Reply<MediaInfo>),
    LoadStream(Box<NetStream>, Reply<MediaInfo>),
    SetNext(Option<Box<Next>>, Reply<()>),
    /// Take noise out of the live input of that name, or leave it in.
    SetCleaner(String, Option<Box<Cleaner>>, Reply<()>),
    Play(Reply<()>),
    Pause,
    Stop,
    Seek(u64),
    SetProcessing(ProcessingConfig),
    /// The ears that the person loaded, for `ears: own`.
    SetOwnEars(Option<Arc<Ears>>),
    SetBass(BassSettings, Reply<()>),
    SetSeat(Seat, Reply<()>),
    /// The layout's speakers, and each one's stereo-zone fold.
    SetLayout(Vec<SpeakerDescriptor>, Vec<(f32, f32)>, Reply<()>),
    /// Layout and routes together, without a click while playing.
    SwitchLayout(Box<SpeakerLayout>, Vec<Route>, Reply<()>),
    SetRouting(Vec<Route>, Reply<()>),
    SetZones(Vec<String>, Reply<()>),
    SetDefaultSink(String, Reply<()>),
    ReopenSink(String, Reply<()>),
    TestTone(Option<String>, Reply<()>),
    OutputRate(Reply<u32>),
    PlaySignal(SignalPlan, Reply<()>),
    SetTap(Option<OutputTap>),
    /// Make the music, or the voices in it, this much louder, dB.
    SetLift(Lift, f32),
    Follow(SyncSender<Arc<Playing>>),
    #[cfg(feature = "anc")]
    WiredSpeakers(Reply<Vec<WiredSpeaker>>),
    Shutdown,
}

/// A signal played on several speakers in turn, for measuring them.
#[derive(Clone, Debug)]
pub struct SignalPlan {
    pub signal: Arc<Vec<f32>>,
    /// Each speaker and the frame its copy of the signal starts at.
    pub steps: Vec<(String, u64)>,
    /// Frames the plan lasts, silence after the last signal included.
    pub total_frames: u64,
}

/// How far a [`SignalPlan`] has been played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MeasurementProgress {
    pub played_frames: u64,
    pub total_frames: u64,
    /// The output that all its speakers play on, if it is one. Its frames
    /// don't slip meanwhile, so its speakers can be timed exactly.
    pub output: Option<String>,
}

/// What the engine wrote to its sinks while the tap was installed: per
/// sink id, one sample vector per channel.
#[derive(Clone, Debug, Default)]
pub struct TapData {
    pub sinks: Vec<(String, Vec<Vec<f32>>)>,
}

/// What the room's outputs play, block by block.
#[derive(Debug)]
pub struct Playing {
    pub block: Played,
    /// An output that plays nobody knows how much later. It isn't in `block`.
    pub untimed: Option<String>,
}

/// A layout speaker on a wired output of this computer, which is open.
#[cfg(feature = "anc")]
#[derive(Clone)]
pub struct WiredSpeaker {
    pub speaker: SpeakerDescriptor,
    /// Where sound for it gets in past the engine.
    pub overlay: Arc<audio_ninja::sink::overlay::Overlay>,
    pub channel: usize,
}

/// Blocks that wait for a follower: a good second.
const FOLLOWED_BLOCKS: usize = 64;

/// Shared with the engine thread by [`AudioEngineHandle::set_tap`].
pub type OutputTap = Arc<Mutex<TapData>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum PlayState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Health of one open sink.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SinkStatus {
    pub id: String,
    pub channels: usize,
    pub sample_rate: u32,
    pub queued_frames: usize,
    pub underruns: u64,
    pub overruns: u64,
    pub device_errors: u64,
    /// The master sink paces the engine and defines the position.
    pub master: bool,
    /// How far this sink is behind (+) or ahead (−) of the timeline.
    pub timeline_error_ms: Option<f64>,
    /// Frames skipped (+) or repeated (−) in this run to follow the
    /// timeline as the device's clock drifts.
    pub slipped_frames: i64,
    /// How far behind the room it plays on purpose: a Bluetooth stereo zone.
    /// `timeline_error_ms` is measured from there.
    pub behind_ms: f64,
    /// Time the device takes to play what it is handed: as it reports it, or
    /// what a Bluetooth output is taken to need or was set to.
    pub device_latency_ms: f64,
    /// Where the time goes from decoding a frame to hearing it.
    pub latency: Vec<LatencyStageMs>,
    pub total_latency_ms: f64,
}

/// A network speaker that asks for what it hears.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ListenerStatus {
    /// Its sink id, `rtp:<speaker id>`.
    pub id: String,
    pub name: String,
    /// `channel:<speaker id>`, `stereo_zone` or `binaural`.
    pub mode: RenderMode,
    /// Which way the listener faces, in degrees to the right of the front.
    pub facing: i16,
    /// Why it does not hear what it asked for.
    pub problem: Option<String>,
    pub underruns: u64,
    pub device_errors: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LatencyStageMs {
    pub name: String,
    pub ms: f64,
}

/// Bass management: what is set, and what it does now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct BassStatus {
    pub settings: BassSettings,
    /// Speakers that play the LFE and the small speakers' bass. Empty when
    /// nothing is loaded, there is no layout, the room plays the headphone
    /// render, or no speaker can take them.
    pub plays_on: Vec<String>,
    /// Small speakers whose bass goes to those.
    pub crossed_over: Vec<String>,
}

/// Where the listener sits, and what that changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SeatStatus {
    pub seat: Seat,
    /// Each speaker that plays, on top of its own delay and level. Empty at
    /// the main seat.
    pub changes: Vec<SpeakerChange>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeakerLevel {
    pub speaker_id: String,
    #[serde(flatten)]
    pub levels: ChannelLevels,
}

/// What followed the track before it without a pause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Followed {
    /// Its [`Next::id`].
    pub id: String,
    /// The snapshot's `load_seq` and `track_ends` when it was first heard.
    pub load_seq: u64,
    pub track_ends: u64,
}

/// State published by the engine thread for the API to read.
#[derive(Clone, Debug, Default, Serialize)]
pub struct EngineSnapshot {
    pub state: PlayState,
    pub file: Option<PathBuf>,
    /// The live input being played instead of a file.
    pub live: Option<LiveStatus>,
    /// The network stream being played instead of a file.
    pub stream: Option<NetStreamStatus>,
    /// Counts what has been loaded or has followed (file, live input or
    /// stream), so a watcher can tell whether what it loaded is still there.
    pub load_seq: u64,
    /// Counts the times playback reached the end of what was loaded and
    /// nothing followed.
    pub track_ends: u64,
    /// What waits to follow, or is queued behind what is heard: the
    /// [`Next::id`].
    #[serde(skip)]
    pub next: Option<String>,
    /// The last that followed like that.
    #[serde(skip)]
    pub followed: Option<Followed>,
    /// How long it still plays, if that is known.
    #[serde(skip)]
    pub remaining: Option<Duration>,
    pub media: Option<MediaInfo>,
    /// What the file or stream says about itself. `now_playing.rs` makes
    /// the most of it.
    #[serde(skip)]
    pub tags: Arc<Tags>,
    /// Its cover.
    #[serde(skip)]
    pub cover: Option<Artwork>,
    /// Frames played (audible position).
    pub position: u64,
    pub input_levels: Vec<ChannelLevels>,
    /// Channels of the master sink.
    pub output_levels: Vec<ChannelLevels>,
    /// One entry per layout speaker (after trim and delay in manual mode).
    pub speaker_levels: Vec<SpeakerLevel>,
    pub clipped: bool,
    /// Sum over open sinks.
    pub underruns: u64,
    /// Open sinks, comma separated; the master first.
    pub output_name: Option<String>,
    pub sinks: Vec<SinkStatus>,
    /// How long everything waits for a Bluetooth output that is one speaker.
    pub added_delay_ms: f64,
    pub default_sink: Option<String>,
    pub routes: Vec<Route>,
    /// Stereo-zone sinks playing a downmix of the whole layout.
    pub zones: Vec<String>,
    /// Network speakers that ask for a channel, a stereo mix or a headphone
    /// mix, while they are there.
    pub listeners: Vec<ListenerStatus>,
    pub layout_speakers: Vec<String>,
    /// Without routes: the channel of the open output that each layout speaker
    /// plays on. Empty while none is open.
    #[serde(skip)]
    pub auto_channels: Vec<Option<usize>>,
    /// Speaker currently playing the test tone.
    pub test_tone: Option<String>,
    /// Progress of the signal plan being played, if any.
    pub measurement: Option<MeasurementProgress>,
    /// How far the master sink is behind (+) or ahead (−) of the
    /// presentation timeline, while audio is running.
    pub timeline_error_ms: Option<f64>,
    pub processing: ProcessingConfig,
    pub bass: BassStatus,
    pub seat: SeatStatus,
    pub last_error: Option<String>,
}

/// A live input source and how it is doing.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LiveStatus {
    pub device: String,
    #[serde(flatten)]
    pub stats: LiveStats,
}

impl EngineSnapshot {
    pub fn routing_mode(&self) -> &'static str {
        if self.routes.is_empty() {
            "auto"
        } else {
            "manual"
        }
    }

    /// The output and the channel a layout speaker plays on, while that is
    /// open.
    pub fn wire_of(&self, speaker: &str) -> Option<(String, usize)> {
        if !self.routes.is_empty() {
            let route = self.routes.iter().find(|r| r.speaker_id == speaker)?;
            return Some((route.sink_id.clone(), route.channel));
        }
        let index = self.layout_speakers.iter().position(|s| s == speaker)?;
        let channel = self.auto_channels.get(index).copied().flatten()?;
        let master = self.sinks.iter().find(|s| s.master)?;
        Some((master.id.clone(), channel))
    }
}

/// Cheap, cloneable access to the engine thread.
#[derive(Clone)]
pub struct AudioEngineHandle {
    tx: Sender<Command>,
    snapshot: Arc<Mutex<EngineSnapshot>>,
    clock: Arc<MonotonicClock>,
}

impl AudioEngineHandle {
    fn request<T>(&self, make: impl FnOnce(Reply<T>) -> Command) -> Result<T, ControlError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.tx
            .send(make(reply_tx))
            .map_err(|_| ControlError::Conflict("audio engine is not running".into()))?;
        reply_rx
            .recv_timeout(REPLY_TIMEOUT)
            .map_err(|_| ControlError::Conflict("audio engine did not respond".into()))?
    }

    /// Open a file. Blocks until the engine has probed it.
    pub fn load(&self, path: PathBuf) -> Result<MediaInfo, String> {
        self.load_mix(path, None)
    }

    /// Like [`Self::load`], playing IAMF mix presentation `mix` instead of
    /// the one that fits the speakers best.
    pub fn load_mix(&self, path: PathBuf, mix: Option<u32>) -> Result<MediaInfo, String> {
        self.request(|r| Command::Load(path, mix, r))
            .map_err(|e| e.to_string())
    }

    /// Play a live input instead of a file (stopped until Play).
    pub fn load_live(&self, input: LiveInput) -> Result<MediaInfo, String> {
        self.request(|r| Command::LoadLive(Box::new(input), r))
            .map_err(|e| e.to_string())
    }

    /// Take noise out of the live input called `device` with `cleaner`, or
    /// leave it in. Does nothing if something else is loaded by now.
    pub fn set_cleaner(
        &self,
        device: String,
        cleaner: Option<Cleaner>,
    ) -> Result<(), ControlError> {
        self.request(|r| Command::SetCleaner(device, cleaner.map(Box::new), r))
    }

    /// Play a network stream instead of a file (stopped until Play).
    pub fn load_stream(&self, stream: NetStream) -> Result<MediaInfo, String> {
        self.request(|r| Command::LoadStream(Box::new(stream), r))
            .map_err(|e| e.to_string())
    }

    /// Have `next` follow what plays when that ends, without a pause, or take
    /// back what was to follow. Loading something else takes it back too.
    /// Refused if it can't follow without one.
    pub fn set_next(&self, next: Option<Next>) -> Result<(), ControlError> {
        self.request(|r| Command::SetNext(next.map(Box::new), r))
    }

    /// Start playback. Blocks until the output is running.
    pub fn play(&self) -> Result<(), String> {
        self.request(Command::Play).map_err(|e| e.to_string())
    }

    pub fn pause(&self) {
        let _ = self.tx.send(Command::Pause);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }

    pub fn seek(&self, frame: u64) {
        let _ = self.tx.send(Command::Seek(frame));
    }

    pub fn set_processing(&self, cfg: ProcessingConfig) {
        // Reflect the new settings immediately so a following GET sees them.
        if let Ok(mut snap) = self.snapshot.lock() {
            snap.processing = cfg.clone();
        }
        let _ = self.tx.send(Command::SetProcessing(cfg));
    }

    /// The ears that [`crate::ears::EarsSetting::Own`] stands for.
    pub fn set_own_ears(&self, ears: Option<Arc<Ears>>) {
        let _ = self.tx.send(Command::SetOwnEars(ears));
    }

    /// Change bass management, with a glide while playing.
    pub fn set_bass(&self, settings: BassSettings) -> Result<(), ControlError> {
        self.request(|r| Command::SetBass(settings, r))
    }

    /// Centre the sound on `seat`. While playing, the change fades in.
    pub fn set_seat(&self, seat: Seat) -> Result<(), ControlError> {
        self.request(|r| Command::SetSeat(seat, r))
    }

    /// Tell the engine the layout's speaker ids, in order. Routes for
    /// speakers that are gone are dropped.
    ///
    /// Ids say little about a speaker: the presets' ids stand where the
    /// presets have them, others straight ahead, and stereo zones fold by
    /// id. [`Self::apply_layout`] knows where the speakers really are.
    pub fn set_layout(&self, speakers: Vec<String>) -> Result<(), ControlError> {
        let gains = speakers
            .iter()
            .map(|s| audio_ninja::router::stereo_zone_gains(s))
            .collect();
        let speakers = speakers_by_id(speakers);
        self.request(|r| Command::SetLayout(speakers, gains, r))
    }

    /// Give the engine a layout. Content is placed on its speakers by
    /// position; routes for speakers that are gone are dropped; how each
    /// speaker folds into a stereo zone is decided from its label, kind and
    /// position.
    pub fn apply_layout(&self, layout: &audio_ninja::SpeakerLayout) -> Result<(), ControlError> {
        let speakers = layout.speakers.clone();
        let gains = audio_ninja::router::ZoneDownmix::from_layout(layout)
            .gains()
            .to_vec();
        self.request(|r| Command::SetLayout(speakers, gains, r))
    }

    /// Change the layout and the routes in one step. While playing it is a
    /// short mute (fade out, swap, fade in) instead of a click. Every route
    /// must name a speaker of `layout` and a sink that can open; if not, the
    /// old layout and routes stay.
    pub fn switch_layout(
        &self,
        layout: &SpeakerLayout,
        routes: Vec<Route>,
    ) -> Result<(), ControlError> {
        let layout = Box::new(layout.clone());
        self.request(|r| Command::SwitchLayout(layout, routes, r))
    }

    /// Replace the routes. An empty list returns to auto routing.
    pub fn set_routing(&self, routes: Vec<Route>) -> Result<(), ControlError> {
        self.request(|r| Command::SetRouting(routes, r))
    }

    /// Choose the stereo-zone sinks (each must report `stereo_zone`). They
    /// play a downmix of the whole layout next to the routed speakers.
    pub fn set_zones(&self, zones: Vec<String>) -> Result<(), ControlError> {
        self.request(|r| Command::SetZones(zones, r))
    }

    /// Choose the sink used by auto routing.
    pub fn set_default_sink(&self, id: String) -> Result<(), ControlError> {
        self.request(|r| Command::SetDefaultSink(id, r))
    }

    /// Open a sink anew if it is open, because the way it is used changed.
    /// Playback goes on from where it was.
    pub fn reopen_sink(&self, id: String) -> Result<(), ControlError> {
        self.request(|r| Command::ReopenSink(id, r))
    }

    /// Play the test tone on one speaker, or stop it with `None`.
    pub fn test_tone(&self, speaker: Option<String>) -> Result<(), ControlError> {
        self.request(|r| Command::TestTone(speaker, r))
    }

    /// The sample rate the outputs run at, opening them if needed. A
    /// signal for [`AudioEngineHandle::play_signal`] must be at this rate.
    pub fn output_rate(&self) -> Result<u32, ControlError> {
        self.request(Command::OutputRate)
    }

    /// Play a signal plan with every route's trim, delay and EQ bypassed.
    /// Like the test tone it needs playback paused or stopped, and it ends
    /// with `test_tone(None)`.
    pub fn play_signal(&self, plan: SignalPlan) -> Result<(), ControlError> {
        self.request(|r| Command::PlaySignal(plan, r))
    }

    /// Copy everything written to the sinks into `tap` until it is
    /// replaced or removed with `None`.
    pub fn set_tap(&self, tap: Option<OutputTap>) {
        let _ = self.tx.send(Command::SetTap(tap));
    }

    /// Make everything, or the voices in it, `db` louder on top of the volume,
    /// but never above full volume.
    pub fn set_lift(&self, lift: Lift, db: f32) {
        let _ = self.tx.send(Command::SetLift(lift, db));
    }

    /// The layout's speakers on wired outputs of this computer, opening them if
    /// needed. Refused while something plays.
    #[cfg(feature = "anc")]
    pub fn wired_speakers(&self) -> Result<Vec<WiredSpeaker>, ControlError> {
        self.request(Command::WiredSpeakers)
    }

    /// Get every block that is played from now on, a little before it is due.
    /// Test tones and measuring signals are left out. Whoever falls a second
    /// behind misses some.
    pub fn follow(&self) -> Receiver<Arc<Playing>> {
        let (tx, rx) = mpsc::sync_channel(FOLLOWED_BLOCKS);
        let _ = self.tx.send(Command::Follow(tx));
        rx
    }

    /// The engine clock that presentation timestamps are measured on.
    pub fn clock(&self) -> Arc<MonotonicClock> {
        self.clock.clone()
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Owns the engine thread; dropping it shuts the thread down.
pub struct AudioEngine {
    handle: AudioEngineHandle,
    thread: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn spawn(kind: OutputKind) -> Self {
        let (tx, rx) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(EngineSnapshot::default()));
        let thread_snapshot = snapshot.clone();
        let clock = Arc::new(MonotonicClock::new());
        let thread_clock = clock.clone();
        // Built here, so its first snapshot is published before `spawn`
        // returns: a request that arrives at once sees the default sink.
        let engine = EngineThread::new(kind, rx, thread_snapshot, thread_clock);
        let thread = std::thread::Builder::new()
            .name("audio-ninja-engine".into())
            .spawn(move || engine.run())
            .expect("spawn audio engine thread");
        Self {
            handle: AudioEngineHandle {
                tx,
                snapshot,
                clock,
            },
            thread: Some(thread),
        }
    }

    pub fn handle(&self) -> AudioEngineHandle {
        self.handle.clone()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.handle.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Speakers known only by id: the presets' ids (and `L`, `R`) stand where the
/// presets have them, others straight ahead.
pub(super) fn speakers_by_id(ids: Vec<String>) -> Vec<SpeakerDescriptor> {
    let presets = ["5.1", "9.1.6"].map(SpeakerLayout::from_preset);
    let wide = ids.iter().any(|s| s == "RL" || s == "RR");
    ids.into_iter()
        .map(|id| {
            let known = match id.as_str() {
                "L" => "FL",
                "R" => "FR",
                other => other,
            };
            let mut speaker = presets
                .iter()
                .skip(usize::from(wide))
                .flatten()
                .find_map(|p| p.by_id(known).cloned())
                .unwrap_or_else(|| SpeakerDescriptor::new(id.clone(), 0.0, 0.0, 1.0));
            speaker.id = id;
            speaker
        })
        .collect()
}
