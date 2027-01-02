// SPDX-License-Identifier: Apache-2.0

//! Real-time audio engine.
//!
//! A dedicated thread owns the decoder, the renderer, the router and the
//! sinks. The REST handlers talk to it through an [`AudioEngineHandle`]:
//! commands go in over a channel and state comes back as an [`EngineSnapshot`].
//!
//! ```text
//! FileDecoder → meter(in) → ReferenceRenderer → bass ─┬─ auto:   default sink
//!                     (or the test tone)              └─ manual: ChannelRouter
//!                                                         (trim, delay) → one block per sink
//!     → rtrb ring per sink → consumer (cpal callback | null thread)
//! ```
//!
//! Bass management ([`audio_ninja::bass`]) needs a layout and works on the
//! room's copy of the bed (below), after the volume. Stereo zones and
//! listeners' mixes are made from the bed as it was before. So is the seat
//! ([`audio_ninja::seat`]): on either side of bass management, for the room's
//! speakers only.
//!
//! The renderer places the content's channels by position onto the *bed*: one
//! channel per layout speaker, or per channel of the sink when there is no
//! layout. *Auto* routing (no routes) plays it on the default sink, each
//! speaker on the channel [`SinkInfo::auto_channels`] gives it. *Manual* routing wires each layout speaker to a sink channel.
//! The first sink is the master: it paces decoding and its consumed frames
//! are the audible position. Other sinks take what fits; the rest is counted
//! as overruns. Network speakers that ask for a channel or a mix of their own
//! are fed from the same bed next to the sinks (`listeners.rs`). Each sink's drift from the timeline is followed by
//! slipping single frames (`Outputs::align` in `outputs.rs`).

mod handle;
mod listeners;
mod outputs;
mod track;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use audio_ninja::bass::{BassPlan, BassStage, BedSpeaker};
use audio_ninja::clock::{Clock, MediaTimeline, MonotonicClock};
use audio_ninja::decode::MediaInfo;
use audio_ninja::hrtf::{Ears, Head};
use audio_ninja::layout::Label;
use audio_ninja::listener::{Limiter, RenderMode};
use audio_ninja::live::LiveInput;
use audio_ninja::meter::measure_into;
use audio_ninja::render::{Content, ReferenceRenderer, RenderOptions, Renderer};
use audio_ninja::resample::Resampler;
use audio_ninja::room_noise::{Lifter, Played};
use audio_ninja::router::{
    stereo_zone_gains_for, validate_routes, ChannelRouter, Route, SinkSlot, ZoneDownmix,
};
use audio_ninja::seat::{changes, Seat, SeatPlan, SeatStage};
use audio_ninja::sink::{
    default_sink_id, open_sink_for_speakers, open_sink_with_channels, probe_sink, probe_wired, rtp,
    OutputUse, SinkError, SinkInfo, SinkKind, SpeakerSink,
};
use audio_ninja::spatial::{
    labels_for_count, room_labels, speaker_at, speakers_for_count, PositionMap, Spread,
};
use audio_ninja::{AudioBlock, SpeakerDescriptor, SpeakerLayout};

use crate::ears::EarsSetting;
use tracing::{info, warn};

#[cfg(feature = "anc")]
pub use handle::WiredSpeaker;
pub use handle::{
    AudioEngine, AudioEngineHandle, BassStatus, ControlError, EngineSnapshot, Followed,
    LatencyStageMs, ListenerStatus, LiveStatus, MeasurementProgress, OutputKind, OutputTap,
    PlayState, Playing, SeatStatus, SignalPlan, SinkStatus, SpeakerLevel, TapData,
};
use handle::{Command, Reply};
use listeners::{Bed, Listeners};
use outputs::{update_speaker_levels, write_block, Outputs, StartPlan};
pub use track::Next;
use track::{Read, Source, Track};

/// Frames decoded and rendered per block.
pub const BLOCK_FRAMES: usize = 1024;
/// Sample rate used when nothing is loaded (test tone).
const IDLE_SAMPLE_RATE: u32 = 48_000;
/// How long the handle waits for the engine to answer a request.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// How long to wait for a consumer to drop queued audio.
const FLUSH_TIMEOUT: Duration = Duration::from_millis(500);
/// Minimum interval between snapshot updates while playing.
const PUBLISH_INTERVAL: Duration = Duration::from_millis(20);
/// How often the engine looks for network speakers that ask for a mix.
const LISTENER_INTERVAL: Duration = Duration::from_millis(100);
/// Longest Play waits for a live input to build its backlog.
const LIVE_START_WAIT: Duration = Duration::from_millis(500);
/// Why nothing about the speakers can change now.
pub const CALIBRATION_RUNS: &str = "a calibration is running; let it finish or cancel it first";
/// Test tone at −20 dBFS: 1 kHz, or 50 Hz on a subwoofer, which every
/// subwoofer plays and which is below its usual crossover.
const TONE_HZ: f32 = 1000.0;
const SUBWOOFER_TONE_HZ: f32 = 50.0;
const TONE_AMPLITUDE: f32 = 0.1;
/// Output starts this far ahead of now, plus the device's own latency, so
/// every sink knows exactly when the first frame is heard.
const MIN_START_LEAD_NS: i64 = 50_000_000;
const MAX_START_LEAD_NS: i64 = 500_000_000;
const START_MARGIN_NS: i64 = 20_000_000;
/// The prefill stops this long before the start, so a slow fill cannot
/// make the start late (the run loop then keeps filling).
const PREFILL_GUARD_NS: i64 = 5_000_000;
/// How long to wait for a just-opened device to report its latency.
const DEVICE_LATENCY_WAIT: Duration = Duration::from_millis(250);
/// Longest wait for a device to start playing after it was opened.
const DEVICE_WAKE_WAIT: Duration = Duration::from_secs(3);
/// Rates the outputs fall back to, in order, when a sink refuses the
/// file's: the file is then resampled.
const FALLBACK_RATES: [u32; 3] = [48_000, 44_100, 96_000];
/// From outputs that run slower than this, the next track starts anew at its
/// own rate rather than go on without its treble.
const FULL_RANGE_RATE: u32 = 44_100;
/// A layout switch while playing fades out this long, swaps, and fades in.
const SWITCH_FADE_MS: u32 = 20;
/// Longest a layout switch waits for a source to deliver the audio to fade
/// out (a stalled live input or stream has none).
const SWITCH_FADE_WAIT: Duration = Duration::from_millis(150);
/// Longest a layout switch that changes sinks waits for the queued audio.
const SWITCH_PLAY_OUT: Duration = Duration::from_millis(2500);

/// Everything that exists once something is loaded.
struct Session {
    /// What is decoded.
    track: Track,
    /// What is still heard, while `track` has only just followed it.
    before: Option<Before>,
    renderer: ReferenceRenderer,
    /// The rate the renderer and outputs run at.
    out_rate: u32,
    /// Converts the track to `out_rate`, when that differs.
    resampler: Option<Resampler>,
    /// Decoder hit end of stream; waiting for the ring to empty.
    draining: bool,
    /// Playback reached the end; Play restarts from the top.
    at_end: bool,
}

/// A track that was decoded to its end.
struct Before {
    track: Track,
    /// The master's `frames_played` when its last frame has been played.
    until: u64,
}

impl Session {
    /// The track that is heard.
    fn heard(&self) -> &Track {
        self.before.as_ref().map_or(&self.track, |b| &b.track)
    }

    /// Its position, from the master's output frames.
    fn position(&self, frames_played: u64) -> u64 {
        self.heard().position(frames_played, self.out_rate)
    }
}

struct Tone {
    speaker: String,
    /// Bed channel carrying the tone.
    channel: usize,
    hz: f32,
    phase: f32,
    /// Where the loaded file was before the tone started.
    resume_at: Option<u64>,
    /// A signal plan played instead of the sine.
    program: Option<Program>,
}

struct Program {
    signal: Arc<Vec<f32>>,
    /// Bed channel, and the frame the signal starts at.
    steps: Vec<(usize, u64)>,
    total: u64,
    /// Frames generated so far.
    pos: u64,
    /// Master `frames_played` when the plan started.
    played_base: u64,
    /// The one output it plays on.
    output: Option<String>,
}

/// Where a layout switch is in its short mute; frames done so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fade {
    None,
    /// Applied after the router, so that what its delay lines still hold
    /// fades too.
    Out(usize),
    /// Silent: nothing is written until the new layout is in place.
    Held,
    /// Applied before the router, so that delayed speakers fade in too.
    In(usize),
}

struct EngineThread {
    rx: Receiver<Command>,
    clock: Arc<MonotonicClock>,
    published: Arc<Mutex<EngineSnapshot>>,
    snap: EngineSnapshot,
    /// Auto routing may fall back to the null sink when the default fails.
    fallback: bool,
    default_sink: Option<String>,
    /// The ears that the person loaded.
    own_ears: Option<Arc<Ears>>,
    routes: Vec<Route>,
    /// Stereo-zone sinks, fed a downmix of the whole layout.
    zones: Vec<String>,
    /// The layout's speaker ids, in order.
    layout: Vec<String>,
    /// The same speakers, with where they stand.
    room: Vec<SpeakerDescriptor>,
    /// How each layout speaker folds into a stereo zone, `(left, right)`.
    zone_gains: Vec<(f32, f32)>,
    /// The auto sink's channel for each layout speaker, and as a map.
    auto_channels: Vec<Option<usize>>,
    auto_wiring: PositionMap,
    /// Folds the bed onto the speakers the auto sink reaches while stereo
    /// zones or listeners need the whole bed; otherwise the renderer places
    /// content on those itself.
    sink_fold: Option<PositionMap>,
    folded: AudioBlock,
    /// The bed is in the auto sink's channel order, not the layout's.
    bed_for_sink: bool,
    /// The speakers that an IAMF file is rendered for, and whether that is
    /// headphones instead.
    rendered_for: (Vec<SpeakerDescriptor>, bool),
    bass: BassStage,
    /// The sound of the room centred on `snap.seat`.
    seat: SeatStage,
    /// The bed after bass management: what the room's speakers play.
    managed: AudioBlock,
    outputs: Option<Outputs>,
    session: Option<Session>,
    /// What follows when the track ends.
    next: Option<Next>,
    tone: Option<Tone>,
    tap: Option<OutputTap>,
    opts: RenderOptions,
    interleaved: Vec<f32>,
    last_publish: Instant,
    /// The volume gain applied to the last block (ramped toward the
    /// setting).
    volume: f32,
    /// The setting when the last block was made.
    volume_before: f32,
    /// Makes the music louder in a noisy room, and by how much it did, dB.
    lifter: Lifter,
    lifted_db: f32,
    /// Who wants to know what the room plays.
    followers: Vec<SyncSender<Arc<Playing>>>,
    fade: Fade,
    /// Network speakers that asked for something when last looked at.
    asking: Vec<rtp::Listener>,
    asked_at: Instant,
}

impl EngineThread {
    fn new(
        kind: OutputKind,
        rx: Receiver<Command>,
        published: Arc<Mutex<EngineSnapshot>>,
        clock: Arc<MonotonicClock>,
    ) -> Self {
        let (default_sink, fallback) = match kind {
            OutputKind::Null => (Some("null".to_string()), false),
            OutputKind::Cpal => (default_sink_id(), false),
            OutputKind::Auto => (default_sink_id().or_else(|| Some("null".into())), true),
        };
        let snap = EngineSnapshot {
            default_sink: default_sink.clone(),
            ..Default::default()
        };
        if let Ok(mut p) = published.lock() {
            *p = snap.clone();
        }
        Self {
            rx,
            clock,
            published,
            snap,
            fallback,
            default_sink,
            own_ears: None,
            routes: Vec::new(),
            zones: Vec::new(),
            layout: Vec::new(),
            room: Vec::new(),
            zone_gains: Vec::new(),
            auto_channels: Vec::new(),
            auto_wiring: PositionMap::by_index(0, 0),
            sink_fold: None,
            folded: AudioBlock::silence(0, 0, IDLE_SAMPLE_RATE),
            bed_for_sink: false,
            rendered_for: Default::default(),
            bass: BassStage::default(),
            seat: SeatStage::default(),
            managed: AudioBlock::silence(0, 0, IDLE_SAMPLE_RATE),
            outputs: None,
            session: None,
            next: None,
            tone: None,
            tap: None,
            // `RenderOptions::default()` enables loudness normalization; the
            // engine only normalizes when `/processing` asks for it.
            opts: RenderOptions {
                target_loudness: None,
                ..Default::default()
            },
            interleaved: Vec::with_capacity(BLOCK_FRAMES * 8),
            last_publish: Instant::now(),
            volume: 1.0,
            volume_before: 1.0,
            lifter: Lifter::default(),
            lifted_db: 0.0,
            followers: Vec::new(),
            fade: Fade::None,
            asking: Vec::new(),
            asked_at: Instant::now(),
        }
    }

    fn active(&self) -> bool {
        self.snap.state == PlayState::Playing || self.tone.is_some()
    }

    fn run(mut self) {
        loop {
            // Block briefly for commands when idle; poll when producing audio.
            let first = if self.active() {
                self.rx
                    .try_recv()
                    .map_err(|e| e == TryRecvError::Disconnected)
            } else {
                self.rx
                    .recv_timeout(Duration::from_millis(20))
                    .map_err(|e| e == RecvTimeoutError::Disconnected)
            };
            match first {
                Ok(cmd) => {
                    if !self.handle(cmd) {
                        return;
                    }
                    while let Ok(cmd) = self.rx.try_recv() {
                        if !self.handle(cmd) {
                            return;
                        }
                    }
                }
                Err(true) => return, // all handles dropped
                Err(false) => {}
            }

            if self.asked_at.elapsed() >= LISTENER_INTERVAL {
                self.follow_listeners();
            }
            if self.active() {
                let wrote = self.fill();
                self.hear_next();
                self.check_drained();
                if !wrote {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }

            self.publish(false);
        }
    }

    /// Returns false on shutdown.
    fn handle(&mut self, cmd: Command) -> bool {
        self.hear_next();
        match cmd {
            Command::Load(path, mix, reply) => {
                let r = self.load(path, mix).map_err(|e| self.problem(e));
                self.answer(reply, r);
            }
            Command::LoadLive(input, reply) => {
                let r = self.load_live(input).map_err(|e| self.problem(e));
                self.answer(reply, r);
            }
            Command::LoadStream(stream, reply) => {
                let r = self
                    .load_track(Track::new(Source::Net(stream), None))
                    .map_err(|e| self.problem(e));
                self.answer(reply, r);
            }
            Command::SetNext(next, reply) => {
                let r = self.set_next(next.map(|n| *n));
                self.answer(reply, r);
            }
            Command::SetCleaner(device, cleaner, reply) => {
                if let Some(Source::Live(l)) = self.session.as_mut().map(|s| &mut s.track.source) {
                    if l.name() == device {
                        l.set_cleaner(cleaner);
                    }
                }
                self.answer(reply, Ok(()));
            }
            Command::Play(reply) => {
                let r = self.play();
                self.answer(reply, r);
            }
            Command::Pause => self.pause(),
            Command::Stop => self.stop(),
            Command::Seek(frame) => {
                if let Some(why) = self
                    .session
                    .as_ref()
                    .and_then(|s| s.track.source.seek_refusal())
                {
                    self.snap.last_error = Some(why.into());
                } else {
                    self.seek(frame);
                }
            }
            Command::SetProcessing(cfg) => {
                let head = cfg.ears.head(self.own_ears.as_ref());
                if let Some(s) = &mut self.session {
                    cfg.apply(&mut s.renderer, head);
                }
                // Ramp only while playing: otherwise the next block starts
                // at the new volume (a stored volume at startup included).
                if self.snap.state != PlayState::Playing {
                    self.volume = cfg.volume_gain();
                    self.volume_before = self.volume;
                }
                let ears = self.snap.processing.binaural != cfg.binaural
                    || self.snap.processing.ears != cfg.ears;
                self.snap.processing = cfg;
                self.place_session();
                if ears {
                    self.mix_for_listeners(false);
                }
            }
            Command::SetOwnEars(ears) => {
                self.own_ears = ears;
                let head = self.head();
                if let Some(s) = &mut self.session {
                    s.renderer.set_head(head);
                }
                if self.snap.processing.ears == EarsSetting::Own {
                    self.mix_for_listeners(false);
                }
            }
            Command::SetBass(settings, reply) => {
                self.snap.bass.settings = settings;
                self.place_session();
                self.answer(reply, Ok(()));
            }
            Command::SetSeat(seat, reply) => {
                self.snap.seat.seat = seat;
                self.place_session();
                self.answer(reply, Ok(()));
            }
            Command::SetLayout(speakers, zone_gains, reply) => {
                let r = self.set_layout(speakers, zone_gains);
                self.answer(reply, r);
            }
            Command::SwitchLayout(layout, routes, reply) => {
                let r = self.switch_layout(&layout, routes);
                self.answer(reply, r);
            }
            Command::SetRouting(routes, reply) => {
                let r = self.set_routing(routes);
                self.answer(reply, r);
            }
            Command::SetZones(zones, reply) => {
                let r = self.set_zones(zones);
                self.answer(reply, r);
            }
            Command::SetDefaultSink(id, reply) => {
                let r = self.set_default_sink(id);
                self.answer(reply, r);
            }
            Command::ReopenSink(id, reply) => {
                let r = self.reopen_sink(&id);
                self.answer(reply, r);
            }
            Command::TestTone(speaker, reply) => {
                let r = match speaker {
                    Some(id) => self.start_tone(id),
                    None => {
                        self.stop_tone();
                        Ok(())
                    }
                };
                self.answer(reply, r);
            }
            Command::OutputRate(reply) => {
                let rate = self.tone_rate();
                let r = self
                    .ensure_outputs(rate)
                    .map(|_| self.outputs.as_ref().map_or(rate, |o| o.rate));
                self.answer(reply, r);
            }
            Command::PlaySignal(plan, reply) => {
                let r = self.play_signal(plan);
                self.answer(reply, r);
            }
            Command::SetTap(tap) => self.tap = tap,
            Command::SetLift(lift, db) => self.lifter.set(lift, db),
            Command::Follow(follower) => self.followers.push(follower),
            #[cfg(feature = "anc")]
            Command::WiredSpeakers(reply) => {
                let r = self.wired_speakers();
                self.answer(reply, r);
            }
            Command::Shutdown => return false,
        }
        self.publish(true);
        true
    }

    /// Publish the new state, then reply, so the caller never reads a
    /// snapshot older than its own request.
    fn answer<T>(&mut self, reply: Reply<T>, result: Result<T, ControlError>) {
        self.publish(true);
        let _ = reply.send(result);
    }

    /// Keep what went wrong with playing, for `last_error`. A request that is
    /// only refused is not kept: whoever asked gets the reason.
    fn problem(&mut self, e: ControlError) -> ControlError {
        self.snap.last_error = Some(e.to_string());
        e
    }

    // ===== Outputs =====

    /// Sinks the current routing needs, the master first; stereo zones
    /// come last.
    fn wanted_sinks(&self) -> Result<Vec<String>, ControlError> {
        let mut ids: Vec<String> = Vec::new();
        if self.routes.is_empty() {
            match &self.default_sink {
                Some(id) => ids.push(id.clone()),
                None if self.zones.is_empty() => {
                    return Err(ControlError::Conflict("no default output device".into()))
                }
                None => {}
            }
        }
        for r in &self.routes {
            if !ids.contains(&r.sink_id) {
                ids.push(r.sink_id.clone());
            }
        }
        for z in &self.zones {
            if !ids.contains(z) {
                ids.push(z.clone());
            }
        }
        Ok(ids)
    }

    /// How many of `sinks` (from the front) are routed or the auto-routing
    /// sink; the rest are stereo zones.
    fn routed_count(&self, ids: &[String]) -> usize {
        ids.iter().take_while(|id| !self.zones.contains(id)).count()
    }

    fn build_router(
        &self,
        sinks: &[Box<dyn SpeakerSink>],
        rate: u32,
    ) -> Result<Option<ChannelRouter>, ControlError> {
        if self.routes.is_empty() {
            return Ok(None);
        }
        for s in sinks {
            one_speaker_only(&self.routes, s.info())?;
        }
        let routed = sinks
            .iter()
            .filter(|s| !self.zones.iter().any(|z| z == s.id()));
        let slots: Vec<SinkSlot> = routed
            .map(|s| SinkSlot {
                id: s.id().to_string(),
                channels: s.channels(),
                discrete: s.info().capabilities.discrete_channels,
            })
            .collect();
        ChannelRouter::new(&self.routes, &self.layout, &slots, rate)
            .map(Some)
            .map_err(|e| ControlError::Invalid(e.to_string()))
    }

    /// The sink that the layout's speakers share without routes.
    fn is_auto_sink(&self, id: &str) -> bool {
        self.routes.is_empty() && !self.zones.iter().any(|z| z == id)
    }

    fn open_sink(&self, id: &str, rate: u32) -> Result<Box<dyn SpeakerSink>, SinkError> {
        if self.is_auto_sink(id) {
            return open_sink_for_speakers(id, rate, self.layout.len());
        }
        open_sink_with_channels(id, rate, self.needed_channels(id))
    }

    /// `sink` is as wide as it would be opened now.
    fn is_wide_enough(&self, sink: &dyn SpeakerSink) -> bool {
        let needed = if self.is_auto_sink(sink.id()) {
            sink.info().channels_for(self.layout.len())
        } else {
            self.needed_channels(sink.id())
        };
        sink.channels() >= needed
    }

    /// Channels the routes need on `sink_id`.
    fn needed_channels(&self, sink_id: &str) -> usize {
        self.routes
            .iter()
            .filter(|r| r.sink_id == sink_id)
            .map(|r| r.channel + 1)
            .max()
            .unwrap_or(0)
    }

    fn open_outputs(&self, ids: &[String], rate: u32) -> Result<Outputs, ControlError> {
        let mut sinks = ids
            .iter()
            .map(|id| self.open_sink(id, rate))
            .collect::<Result<Vec<_>, _>>()?;
        // The master paces everything: rather a wired output than a speaker
        // that can be switched off or walk out of range.
        sinks[..self.routed_count(ids)]
            .sort_by_key(|s| s.info().local.is_some_and(|l| l.bluetooth));
        let router = self.build_router(&sinks, rate)?;
        Ok(Outputs {
            routed: self.routed_count(ids),
            zone_mix: self.zone_mix(&sinks, self.routed_count(ids)),
            sinks,
            rate,
            router,
            blocks: Vec::new(),
            zone_block: AudioBlock::silence(0, 0, rate),
            zone_limiter: Limiter::default(),
            listeners: Listeners::default(),
            timeline: None,
            emitted: 0,
            run_start: Vec::new(),
            aligned: Vec::new(),
            drift_ms: Vec::new(),
            slipped: Vec::new(),
            steady: false,
            next_drift_ns: 0,
            start: StartPlan::default(),
            started_lead_ns: 0,
            awaited: false,
            emptied_ns: None,
        })
    }

    /// The open sinks are the wanted ones, with enough channels.
    fn sinks_fit(&self, o: &Outputs, ids: &[String]) -> bool {
        let sorted = |mut ids: Vec<String>| {
            ids.sort();
            ids
        };
        // In any order: a Bluetooth output is not opened as the master.
        sorted(o.ids()) == sorted(ids.to_vec())
            && o.routed == self.routed_count(ids)
            && o.sinks.iter().all(|s| self.is_wide_enough(s.as_ref()))
    }

    /// Make the open sinks match the routing at `rate`. Sinks that are
    /// already right are kept (and keep their queued audio); otherwise the
    /// old sinks are closed first, since devices may not open twice.
    /// Returns true if the sinks were reopened.
    fn ensure_outputs(&mut self, rate: u32) -> Result<bool, ControlError> {
        let ids = self.wanted_sinks()?;
        if let Some(o) = &self.outputs {
            if o.rate == rate && self.sinks_fit(o, &ids) {
                let router = self.build_router(&o.sinks, rate)?;
                let zone_mix = self.zone_mix(&o.sinks, o.routed);
                if let Some(o) = &mut self.outputs {
                    o.router = router;
                    o.zone_mix = zone_mix;
                }
                self.wire_auto_sink();
                self.update_listeners();
                self.mix_for_listeners(false);
                return Ok(false);
            }
        }
        if let Some(old) = self.outputs.take() {
            old.set_running(false);
        }
        let outputs = match self.open_outputs(&ids, rate) {
            Ok(o) => o,
            Err(e)
                if self.fallback
                    && self.routes.is_empty()
                    && self.default_sink.is_some()
                    && ids[0] != "null" =>
            {
                warn!("cannot use {} ({e}); falling back to the null sink", ids[0]);
                let mut ids = ids.clone();
                ids[0] = "null".to_string();
                self.open_outputs(&ids, rate)?
            }
            Err(e) => return Err(e),
        };
        info!("audio outputs: {} at {rate} Hz", outputs.ids().join(", "));
        self.snap.output_name = Some(outputs.ids().join(", "));
        self.outputs = Some(outputs);
        self.wire_auto_sink();
        self.update_listeners();
        self.mix_for_listeners(false);
        Ok(true)
    }

    // ===== Listeners =====

    /// Notice network speakers that ask for something else than before.
    fn follow_listeners(&mut self) {
        self.asked_at = Instant::now();
        if listeners::asking() != self.asking && self.update_listeners() {
            self.mix_for_listeners(true);
            self.place_session();
        }
        // A live input holds the latency it started with, which has no room
        // for sending further ahead: start it again with the longer one. That
        // is when the first listener joins, or one turns out to be slow.
        let longer = self.outputs.as_mut().is_some_and(|o| {
            let longer = o.lead_ns() > o.started_lead_ns;
            o.started_lead_ns = o.started_lead_ns.max(o.lead_ns());
            longer
        });
        let live = matches!(
            self.session.as_ref().map(|s| &s.track.source),
            Some(Source::Live(_))
        );
        if live && longer && self.snap.state == PlayState::Playing && self.tone.is_none() {
            if let Some(pos) = self.current_position() {
                self.seek(pos);
            }
        }
    }

    /// Open and close listeners to match who asks. The sinks play on. True if
    /// anything changed.
    fn update_listeners(&mut self) -> bool {
        self.asking = listeners::asking();
        let Some(o) = &mut self.outputs else {
            return false;
        };
        let taken = o.ids();
        let wanted = self
            .asking
            .iter()
            // One channel is what a sink already sends it.
            .filter(|l| l.request.mode.is_mix() || !taken.contains(&listeners::sink_id(&l.id)))
            .cloned()
            .collect();
        let master = o.master().shared().clone();
        o.listeners.update(wanted, o.rate, &master)
    }

    /// Whose head headphones play for.
    fn head(&self) -> Head {
        self.snap.processing.ears.head(self.own_ears.as_ref())
    }

    /// Make the listeners' mixes for the bed as it is now; with `keep`, only
    /// those that are missing.
    fn mix_for_listeners(&mut self, keep: bool) {
        let Some(o) = &mut self.outputs else { return };
        let speakers = if self.room.is_empty() {
            // The bed is the auto sink's channels, or stereo.
            let channels = if o.routed > 0 {
                o.master().channels()
            } else {
                2
            };
            speakers_for_count(channels)
                .or_else(|| speakers_for_count(2))
                .unwrap_or_default()
        } else {
            self.room.clone()
        };
        let bed = Bed {
            speakers,
            ears: self.snap.processing.binaural,
            head: self.snap.processing.ears.head(self.own_ears.as_ref()),
        };
        o.listeners.mix(&bed, o.rate, keep);
    }

    fn listener_status(&self) -> Vec<ListenerStatus> {
        let status = |l: &rtp::Listener| {
            let id = listeners::sink_id(&l.id);
            let heard = self
                .outputs
                .as_ref()
                .and_then(|o| o.listeners.is_heard(&l.id));
            let problem = match &l.request.mode {
                RenderMode::Channel(asked) => {
                    let wired = self.routes.iter().find(|r| r.sink_id == id);
                    match wired {
                        Some(r) if r.speaker_id == *asked => None,
                        Some(r) => Some(format!(
                            "it is wired to {}, and wiring goes before what a speaker asks for",
                            r.speaker_id
                        )),
                        None if heard == Some(false) => {
                            Some(format!("speaker {asked} is not in the layout"))
                        }
                        None => None,
                    }
                }
                _ => None,
            };
            let (underruns, device_errors) = self
                .outputs
                .as_ref()
                .map_or((0, 0), |o| o.listeners.counters(&l.id));
            ListenerStatus {
                id,
                name: l.name.clone(),
                mode: l.request.mode.clone(),
                facing: l.request.facing,
                problem,
                underruns,
                device_errors,
            }
        };
        self.asking.iter().map(status).collect()
    }

    /// Open the outputs at the first of `preferred`, then `FALLBACK_RATES`,
    /// that every sink accepts. Falls back to the null sink (when allowed)
    /// only after every rate failed.
    fn ensure_outputs_at(&mut self, preferred: &[u32]) -> Result<bool, ControlError> {
        let mut rates: Vec<u32> = Vec::new();
        for r in preferred.iter().copied().chain(FALLBACK_RATES) {
            if !rates.contains(&r) {
                rates.push(r);
            }
        }
        let fallback = std::mem::replace(&mut self.fallback, false);
        let mut first_err = None;
        for &rate in &rates {
            match self.ensure_outputs(rate) {
                Ok(reopened) => {
                    self.fallback = fallback;
                    if rate != rates[0] {
                        info!("the sinks refuse {} Hz; resampling to {rate} Hz", rates[0]);
                    }
                    return Ok(reopened);
                }
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        self.fallback = fallback;
        if fallback {
            if let Ok(reopened) = self.ensure_outputs(rates[0]) {
                return Ok(reopened);
            }
        }
        Err(first_err.expect("at least one rate was tried"))
    }

    /// Outputs for the loaded file: its own rate if possible (or, with
    /// `keep`, the rate already open for it).
    fn ensure_session_outputs(&mut self, keep: bool) -> Result<bool, ControlError> {
        let Some(s) = &self.session else {
            return self.ensure_outputs_at(&[IDLE_SAMPLE_RATE]);
        };
        let mut preferred = vec![s.track.media.sample_rate];
        if keep {
            if let Some(o) = &self.outputs {
                preferred.insert(0, o.rate);
            }
        }
        let reopened = self.ensure_outputs_at(&preferred)?;
        self.match_session_rate();
        self.refuse_feedback(
            self.session
                .as_ref()
                .and_then(|s| s.track.source.captures()),
        )?;
        Ok(reopened)
    }

    /// An error if an output is the one that the live input hears: the sound
    /// would come back in, again and again.
    fn refuse_feedback(&self, captured: Option<&str>) -> Result<(), ControlError> {
        let (Some(device), Some(o)) = (captured, &self.outputs) else {
            return Ok(());
        };
        if o.ids()
            .iter()
            .any(|id| id.strip_prefix("cpal:").unwrap_or(id) == device)
        {
            return Err(ControlError::Conflict(format!(
                "Audio Ninja would play on “{device}”, the output it captures; choose another \
                 output for it first"
            )));
        }
        Ok(())
    }

    /// Make the session's renderer and resampler fit the open outputs, and
    /// start the resampler afresh (the decoder has just moved).
    fn match_session_rate(&mut self) {
        let (Some(s), Some(o)) = (&mut self.session, &self.outputs) else {
            return;
        };
        if s.out_rate != o.rate {
            s.out_rate = o.rate;
            let mut renderer = ReferenceRenderer::new(o.rate);
            let head = self.snap.processing.ears.head(self.own_ears.as_ref());
            self.snap.processing.apply(&mut renderer, head);
            renderer.continue_loudness_from(&s.renderer);
            s.renderer = renderer;
        }
        let from = s.track.media.sample_rate;
        match &mut s.resampler {
            _ if from == o.rate => s.resampler = None,
            Some(r) if r.to_rate() == o.rate => r.reset(),
            _ => s.resampler = Some(Resampler::new(from, o.rate, s.track.media.channels)),
        }
        self.place_session();
    }

    /// Tell the session's renderer where its channels go: onto the layout's
    /// speakers, or without a layout onto the sink's channels. Bass management
    /// follows.
    fn place_session(&mut self) {
        self.snap.bass.plays_on.clear();
        self.snap.bass.crossed_over.clear();
        let silent: Vec<String> = self
            .room
            .iter()
            .filter(|s| !self.has_output(s))
            .map(|s| s.id.clone())
            .collect();
        self.update_seat_changes();
        let (Some(s), Some(o)) = (&mut self.session, &self.outputs) else {
            return;
        };
        let auto_sink = (o.router.is_none() && o.routed > 0).then(|| o.master().channels());
        let sink_order = auto_sink.map(|channels| o.master().info().device_channels(channels));
        self.sink_fold = None;
        // The speakers content is placed on, and their channels when what is
        // rendered goes to the auto sink as it is.
        let mut speakers = self.room.clone();
        let mut wires = None;
        if let (Some(sink), false) = (auto_sink, self.room.is_empty()) {
            // Auto routing reaches only the speakers the sink has channels
            // for, so the others' share goes to those.
            let (reached, channels): (Vec<_>, Vec<_>) = self
                .room
                .iter()
                .zip(&self.auto_channels)
                .filter_map(|(s, c)| Some((s.clone(), (*c)?)))
                .unzip();
            if o.mixes_layout() {
                // Stereo zones and listeners get the whole layout all the same: then the
                // bed is that, and the room's copy is folded. The subwoofers'
                // channels stay: bass management knows which of them play.
                let own = room_labels(&self.room);
                let (mains, places): (Vec<_>, Vec<_>) = self
                    .room
                    .iter()
                    .enumerate()
                    .filter(|(i, s)| !s.is_subwoofer() && self.auto_channels[*i].is_some())
                    .map(|(i, s)| (s.clone(), i))
                    .unzip();
                let mut fold = PositionMap::new(&own, &mains, Spread::Front)
                    .rewired(&places, self.room.len() + 1);
                for (i, s) in self.room.iter().enumerate() {
                    let asked = o.listeners.plays(&s.id) && !places.contains(&i);
                    if s.is_subwoofer() || asked {
                        fold = fold.with_direct(i, i);
                    }
                }
                // The LFE's own channel, in a layout without a subwoofer.
                self.sink_fold = Some(fold.with_direct(self.room.len(), self.room.len()));
            } else {
                speakers = reached;
                wires = Some((channels, sink));
            }
        }
        let bass_speakers: Vec<BedSpeaker> = speakers
            .iter()
            .enumerate()
            .map(|(i, s)| BedSpeaker {
                speaker: s.clone(),
                channel: wires.as_ref().map_or(i, |(channels, _)| channels[i]),
                plays: !silent.contains(&s.id),
            })
            .collect();
        // Without a subwoofer the LFE gets a channel of its own after the
        // others, for bass management to find it a place.
        let mut lfe_channel = None;
        if !speakers.is_empty() && !speakers.iter().any(SpeakerDescriptor::is_subwoofer) {
            let extra = wires.as_ref().map_or(speakers.len(), |(_, sink)| *sink);
            lfe_channel = Some(extra);
            if let Some((channels, sink)) = &mut wires {
                channels.push(extra);
                *sink += 1;
            }
        }
        // A file that is rendered here (IAMF) is rendered for those speakers.
        let known = if speakers.is_empty() {
            speakers_for_count(auto_sink.unwrap_or(2)).unwrap_or_default()
        } else {
            speakers.clone()
        };
        self.rendered_for = (known, s.renderer.has_binaural());
        let (known, headphones) = &self.rendered_for;
        let changed = s.track.source.set_room(known, *headphones);
        let rerendered = changed.is_some();
        if let Some(media) = changed {
            if media.channels != s.track.media.channels && s.resampler.is_some() {
                s.resampler = Some(Resampler::new(
                    media.sample_rate,
                    s.out_rate,
                    media.channels,
                ));
            }
            if s.before.is_none() {
                self.snap.media = Some(media.clone());
            }
            self.snap.input_levels.clear();
            s.track.media = media;
        }
        let iamf = s.track.media.iamf.as_ref();
        s.renderer.set_content(Content {
            labels: s.track.media.channel_labels.clone(),
            loudness_lkfs: iamf.and_then(|i| i.loudness_lkfs),
            binaural: iamf.is_some_and(|i| i.binaural),
        });
        let place = |labels: &[Label], channels: usize, spread: Spread| {
            if speakers.is_empty() {
                let map = PositionMap::for_sink(labels, channels, auto_sink.unwrap_or(2), spread);
                return match &sink_order {
                    Some(order) => map.rewired(order, order.len()),
                    None => map,
                };
            }
            let mut speakers = speakers.clone();
            // Channels without a known meaning have no LFE among them.
            if lfe_channel.is_some() && labels.len() == channels {
                speakers.push(speaker_at(Label::Lfe(1)));
            }
            let map = PositionMap::for_room(labels, channels, &speakers, spread);
            match &wires {
                Some((wires, sink)) => map.rewired(wires, *sink),
                None => map,
            }
        };
        let media = &s.track.media;
        let content = place(
            &media.channel_labels,
            media.channels,
            self.snap.processing.spread,
        );
        let ears = labels_for_count(2).unwrap_or_default();
        let headphones = place(&ears, 2, Spread::Front);
        let channels = content.outputs();
        s.renderer.set_placement(content, headphones);
        // Glide only while playing, not under a layout switch's own fade, and
        // only between beds that mean the same.
        let for_sink = wires.is_some();
        let glide = self.snap.state == PlayState::Playing
            && self.fade == Fade::None
            && self.bed_for_sink == for_sink;
        if !glide || rerendered {
            s.renderer.settle_placement();
        }
        self.bed_for_sink = for_sink;

        // Headphones on the room's own output get the whole sound.
        let managed = !self.room.is_empty() && !self.snap.processing.binaural;
        let plan = managed.then(|| {
            BassPlan::new(
                &self.snap.bass.settings,
                &bass_speakers,
                lfe_channel,
                o.rate,
            )
        });
        if let Some(plan) = &plan {
            let ids = |channels: &mut dyn Iterator<Item = usize>| {
                let id = |c| {
                    let s = bass_speakers.iter().find(|s| s.channel == c)?;
                    Some(s.speaker.id.clone())
                };
                channels.filter_map(id).collect()
            };
            self.snap.bass.plays_on = ids(&mut plan.bass_channels());
            self.snap.bass.crossed_over = ids(&mut plan.crossed_channels());
        }
        self.bass.set(plan, glide);
        // Headphones on that output move with the listener.
        let seat = if managed {
            self.snap.seat.seat
        } else {
            Seat::MAIN
        };
        let heard = !self.room.is_empty();
        self.seat.set(
            heard.then(|| SeatPlan::new(seat, &bass_speakers, channels, o.rate)),
            glide,
        );
        // What is played next starts at that seat, and doesn't move there.
        if self.snap.state == PlayState::Stopped {
            self.seat.reset();
        }
    }

    /// Say what the seat changes, for the speakers that play now, or for all
    /// while no output is open.
    fn update_seat_changes(&mut self) {
        let seat = self.snap.seat.seat;
        let heard: Vec<SpeakerDescriptor> = self
            .room
            .iter()
            .filter(|s| !seat.is_main() && (self.outputs.is_none() || self.has_output(s)))
            .cloned()
            .collect();
        self.snap.seat.changes = changes(seat, &heard);
    }

    /// Whether something plays `speaker`'s channel of the bed: its route, the
    /// auto sink, or a network speaker that asks for it.
    fn has_output(&self, speaker: &SpeakerDescriptor) -> bool {
        let Some(o) = &self.outputs else {
            return false;
        };
        let wired = if o.router.is_none() && o.routed > 0 {
            let index = self.layout.iter().position(|id| *id == speaker.id);
            index.is_some_and(|i| self.auto_channels.get(i).copied().flatten().is_some())
        } else {
            self.routes.iter().any(|r| r.speaker_id == speaker.id)
        };
        wired || o.listeners.plays(&speaker.id)
    }

    /// Work out which channel of the auto sink each layout speaker plays on.
    fn wire_auto_sink(&mut self) {
        let auto = self.outputs.as_ref().filter(|o| o.routed > 0);
        let (channels, wires) = match auto.map(Outputs::master) {
            Some(sink) => (
                sink.channels(),
                sink.info().auto_channels(&self.room, sink.channels()),
            ),
            None => (0, vec![None; self.room.len()]),
        };
        self.auto_channels = wires;
        self.snap.auto_channels = match auto {
            Some(o) if o.router.is_none() => self.auto_channels.clone(),
            _ => Vec::new(),
        };
        self.auto_wiring = PositionMap::wiring(&self.auto_channels, channels);
    }

    /// How the bed folds into the stereo zones.
    fn zone_mix(&self, sinks: &[Box<dyn SpeakerSink>], routed: usize) -> ZoneDownmix {
        if !self.layout.is_empty() {
            return ZoneDownmix::from_gains(self.zone_gains.clone());
        }
        // Without a layout the bed is the auto sink's channels, or stereo.
        let sink = sinks.first().filter(|_| routed > 0);
        let channels = sink.map_or(2, |s| s.channels());
        ZoneDownmix::from_gains(match speakers_for_count(channels) {
            Some(speakers) => {
                let mut gains = vec![(0.0, 0.0); channels];
                let device = sink.map_or((0..channels).collect(), |s| {
                    s.info().device_channels(channels)
                });
                for (speaker, channel) in speakers.iter().zip(device) {
                    gains[channel] = stereo_zone_gains_for(speaker);
                }
                gains
            }
            None => vec![(1.0, 0.0), (0.0, 1.0)],
        })
    }

    /// Apply a routing or default-sink change to whatever is playing.
    /// `resume` is the file position from before the change: once the old
    /// sinks are closed it can no longer be read from them.
    fn reconfigure(&mut self, resume: Option<u64>) -> Result<(), ControlError> {
        let needed = self.session.is_some() || self.tone.is_some();
        if !needed && self.outputs.is_none() {
            return Ok(()); // sinks open lazily on load or test tone
        }
        let current = self.outputs.as_ref().map(|o| o.rate);
        let reopened = if self.session.is_some() && self.tone.is_none() {
            self.ensure_session_outputs(true)?
        } else {
            let rate = current.unwrap_or_else(|| self.tone_rate());
            self.ensure_outputs_at(&[rate])?
        };
        if !reopened {
            return Ok(());
        }
        if self.tone.is_some() {
            self.start_output();
        } else if let Some(pos) = resume {
            self.seek(pos);
        }
        Ok(())
    }

    fn current_position(&self) -> Option<u64> {
        let s = self.session.as_ref()?;
        if let Some(t) = &self.tone {
            return t.resume_at;
        }
        match &self.outputs {
            Some(o) => Some(s.position(o.frames_played())),
            // The sinks were lost (a failed reconfigure); keep what was heard.
            None => Some(self.snap.position),
        }
    }

    /// A signal plan plays: what the microphone hears must not change.
    fn measuring(&self) -> bool {
        self.tone.as_ref().is_some_and(|t| t.program.is_some())
    }

    fn refuse_while_measuring(&self) -> Result<(), ControlError> {
        if self.measuring() {
            return Err(ControlError::Conflict(CALIBRATION_RUNS.into()));
        }
        Ok(())
    }

    fn set_layout(
        &mut self,
        room: Vec<SpeakerDescriptor>,
        zone_gains: Vec<(f32, f32)>,
    ) -> Result<(), ControlError> {
        self.refuse_while_measuring()?;
        let speakers: Vec<String> = room.iter().map(|s| s.id.clone()).collect();
        let before = self.routes.len();
        self.routes.retain(|r| speakers.contains(&r.speaker_id));
        if self.routes.len() != before {
            warn!(
                "dropped {} route(s) for speakers no longer in the layout",
                before - self.routes.len()
            );
        }
        if self
            .tone
            .as_ref()
            .is_some_and(|t| !speakers.contains(&t.speaker))
        {
            self.stop_tone();
        }
        self.layout = speakers;
        self.room = room;
        self.zone_gains = zone_gains;
        self.update_seat_changes();
        self.snap.layout_speakers = self.layout.clone();
        self.snap.routes = self.routes.clone();
        self.snap.speaker_levels.clear();
        let resume = self.current_position();
        self.reconfigure(resume)
    }

    /// Change the layout and the routes together, without a click while
    /// playing: fade out, swap, fade in. When the sinks change, what is
    /// queued plays out before they are reopened. On an error the old
    /// layout and routes stay.
    fn switch_layout(
        &mut self,
        layout: &SpeakerLayout,
        routes: Vec<Route>,
    ) -> Result<(), ControlError> {
        let speakers = layout.ids();
        let gains = ZoneDownmix::from_layout(layout).gains().to_vec();
        if same_places(&layout.speakers, &self.room)
            && gains == self.zone_gains
            && routes == self.routes
        {
            // How far away they are matters to another seat, which needs no
            // mute for it.
            self.room = layout.speakers.clone();
            self.place_session();
            return Ok(());
        }
        self.refuse_while_measuring()?;
        self.stop_tone();
        let playing = self.snap.state == PlayState::Playing && self.outputs.is_some();
        if playing {
            self.fade_out();
        }
        let old = (
            std::mem::replace(&mut self.layout, speakers),
            std::mem::replace(&mut self.room, layout.speakers.clone()),
            std::mem::replace(&mut self.zone_gains, gains),
            std::mem::replace(&mut self.routes, routes),
        );
        let same_sinks = match (&self.outputs, self.wanted_sinks()) {
            (Some(o), Ok(ids)) => self.sinks_fit(o, &ids),
            _ => false,
        };
        if playing && !same_sinks {
            self.play_out();
        }
        let resume = self.current_position();
        let fade_in = if playing { Fade::In(0) } else { Fade::None };
        self.fade = fade_in;
        if let Err(e) = self.reconfigure(resume) {
            (self.layout, self.room, self.zone_gains, self.routes) = old;
            self.fade = fade_in;
            if let Err(again) = self.reconfigure(resume) {
                warn!("could not restore the previous layout: {again}");
                self.problem(again);
            }
            return Err(e);
        }
        // Paused: drop what is still queued for the old layout.
        if same_sinks && self.snap.state == PlayState::Paused {
            if let Some(pos) = resume {
                self.seek(pos);
            }
        }
        self.update_seat_changes();
        self.snap.layout_speakers = self.layout.clone();
        self.snap.routes = self.routes.clone();
        self.snap.speaker_levels.clear();
        Ok(())
    }

    /// Queue the fade-out of a layout switch behind what is queued already.
    fn fade_out(&mut self) {
        self.fade = Fade::Out(0);
        let give_up = Instant::now() + SWITCH_FADE_WAIT;
        while self.fade != Fade::Held {
            self.fill();
            let ended = self.session.as_ref().is_none_or(|s| s.draining);
            if ended || Instant::now() >= give_up {
                self.fade = Fade::Held;
            } else if self.fade != Fade::Held {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    /// Let the sinks play what is queued, before they are closed.
    fn play_out(&mut self) {
        let clock = self.clock.clone();
        let Some(o) = &mut self.outputs else { return };
        o.set_draining(true);
        let give_up = Instant::now() + SWITCH_PLAY_OUT;
        while !o.played_out(&clock) && Instant::now() < give_up {
            std::thread::sleep(Duration::from_millis(2));
        }
        // The device still holds its last buffers.
        let device = o
            .master()
            .shared()
            .device_latency_ns
            .load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_nanos(device).min(DEVICE_LATENCY_WAIT));
    }

    fn set_routing(&mut self, routes: Vec<Route>) -> Result<(), ControlError> {
        self.refuse_while_measuring()?;
        if !routes.is_empty() && self.layout.is_empty() {
            return Err(ControlError::Conflict(
                "set a speaker layout before routing speakers".into(),
            ));
        }
        let mut slots: Vec<SinkSlot> = Vec::new();
        for r in &routes {
            if slots.iter().any(|s| s.id == r.sink_id) {
                continue;
            }
            let info = probe_wired(&r.sink_id).map_err(|e| ControlError::Invalid(e.to_string()))?;
            one_speaker_only(&routes, &info)?;
            slots.push(SinkSlot {
                id: info.id,
                channels: info.capabilities.max_channels,
                discrete: info.capabilities.discrete_channels,
            });
        }
        validate_routes(&routes, &self.layout, &slots)
            .map_err(|e| ControlError::Invalid(e.to_string()))?;

        let resume = self.current_position();
        let old = std::mem::replace(&mut self.routes, routes);
        if let Err(e) = self.reconfigure(resume) {
            self.routes = old;
            if let Err(again) = self.reconfigure(resume) {
                warn!("could not restore the previous routing: {again}");
                self.problem(again);
            }
            return Err(e);
        }
        self.snap.routes = self.routes.clone();
        self.snap.speaker_levels.clear();
        Ok(())
    }

    fn set_zones(&mut self, zones: Vec<String>) -> Result<(), ControlError> {
        self.refuse_while_measuring()?;
        for (i, id) in zones.iter().enumerate() {
            if zones[..i].contains(id) {
                return Err(ControlError::Invalid(format!("zone {id} is listed twice")));
            }
            let info = probe_sink(id).map_err(|e| ControlError::Invalid(e.to_string()))?;
            if info.kind == SinkKind::NetworkSpeaker {
                return Err(ControlError::Invalid(format!(
                    "{id} is a network speaker: start it with --mode stereo_zone and it plays \
                     the whole layout by itself"
                )));
            }
            if !info.capabilities.stereo_zone {
                return Err(ControlError::Invalid(format!(
                    "{id} is not a stereo-zone sink; route speakers to it instead"
                )));
            }
        }
        let resume = self.current_position();
        let old = std::mem::replace(&mut self.zones, zones);
        if let Err(e) = self.reconfigure(resume) {
            self.zones = old;
            if let Err(again) = self.reconfigure(resume) {
                warn!("could not restore the previous zones: {again}");
                self.problem(again);
            }
            return Err(e);
        }
        self.snap.zones = self.zones.clone();
        Ok(())
    }

    fn set_default_sink(&mut self, id: String) -> Result<(), ControlError> {
        self.refuse_while_measuring()?;
        probe_sink(&id)?;
        let old = self.default_sink.replace(id);
        let old_fallback = std::mem::replace(&mut self.fallback, false);
        if self.routes.is_empty() {
            let resume = self.current_position();
            if let Err(e) = self.reconfigure(resume) {
                self.default_sink = old;
                self.fallback = old_fallback;
                if let Err(again) = self.reconfigure(resume) {
                    warn!("could not restore the previous sink: {again}");
                    self.problem(again);
                }
                return Err(e);
            }
        }
        self.snap.default_sink = self.default_sink.clone();
        Ok(())
    }

    /// Close a sink that is open and open it again, the way it is used now.
    fn reopen_sink(&mut self, id: &str) -> Result<(), ControlError> {
        let resume = self.current_position();
        match self.outputs.take_if(|o| o.ids().iter().any(|s| s == id)) {
            Some(old) => old.set_running(false),
            None => return Ok(()),
        }
        self.reconfigure(resume).map_err(|e| self.problem(e))
    }

    // ===== Transport =====

    fn load(&mut self, path: PathBuf, mix: Option<u32>) -> Result<MediaInfo, ControlError> {
        let track = Track::open(path, mix).map_err(|e| ControlError::Invalid(e.to_string()))?;
        self.load_track(track)
    }

    fn load_live(&mut self, input: Box<LiveInput>) -> Result<MediaInfo, ControlError> {
        self.load_track(Track::new(Source::Live(input), None))
    }

    fn load_track(&mut self, mut track: Track) -> Result<MediaInfo, ControlError> {
        self.stop_tone();
        if let Some(o) = &self.outputs {
            o.set_running(false);
        }
        self.session = None;
        self.next = None;
        self.snap.state = PlayState::Stopped;

        let media = track.media.clone();
        self.ensure_outputs_at(&[media.sample_rate])?;
        self.refuse_feedback(track.source.captures())?;
        let o = self.outputs.as_mut().unwrap();
        if !o.flush() {
            warn!("output did not flush in time");
        }
        o.set_draining(false);
        track.played_base = o.frames_played();
        let out_rate = o.rate;
        info!(
            "loaded {} ({} Hz, {} ch, {}) → {} ({} ch, {} Hz)",
            track.name(),
            media.sample_rate,
            media.channels,
            media.codec,
            o.ids().join(", "),
            o.master().channels(),
            out_rate
        );

        let mut renderer = ReferenceRenderer::new(out_rate);
        self.snap.processing.apply(&mut renderer, self.head());

        self.snap.live = None;
        self.snap.stream = None;
        self.introduce(&track);
        self.snap.last_error = None;
        self.reset_levels();

        self.session = Some(Session {
            track,
            before: None,
            renderer,
            out_rate,
            resampler: (media.sample_rate != out_rate)
                .then(|| Resampler::new(media.sample_rate, out_rate, media.channels)),
            draining: false,
            at_end: false,
        });
        self.place_session();
        self.bass.reset();
        self.seat.reset();
        Ok(self
            .session
            .as_ref()
            .map_or(media, |s| s.track.media.clone()))
    }

    /// `track` is what plays from now on.
    fn introduce(&mut self, track: &Track) {
        self.snap.file = track.file.clone();
        self.snap.load_seq += 1;
        self.snap.media = Some(track.media.clone());
        (self.snap.tags, self.snap.cover) = track.tags();
    }

    // ===== One track after another =====

    /// Have `next` follow when the track ends, or nothing. Refused where that
    /// needs a pause: the caller then loads it when the track has ended.
    fn set_next(&mut self, next: Option<Next>) -> Result<(), ControlError> {
        self.next = None;
        let Some(mut next) = next else {
            return Ok(());
        };
        let conflict = |why: &str| Err(ControlError::Conflict(why.into()));
        let (Some(s), Some(o)) = (&self.session, &self.outputs) else {
            return conflict("nothing is loaded");
        };
        if s.before.is_some() {
            return conflict("the next track has begun already");
        }
        if s.draining || s.at_end {
            return conflict("the track has ended");
        }
        let media = &next.track.media;
        if o.rate < media.sample_rate.min(FULL_RANGE_RATE) {
            return conflict("the outputs run too slowly for it");
        }
        // Here rather than at the change, because it can take a while.
        let (room, headphones) = &self.rendered_for;
        if let Some(media) = next.track.source.set_room(room, *headphones) {
            next.track.media = media;
        }
        self.next = Some(next);
        Ok(())
    }

    /// The next track goes on in the block in which this one ends, as if they
    /// were one: they have the same rate and the same channels.
    fn next_joins(&self) -> bool {
        let (Some(s), Some(next)) = (&self.session, &self.next) else {
            return false;
        };
        let (a, b) = (&s.track.media, &next.track.media);
        s.before.is_none()
            && a.sample_rate == b.sample_rate
            && a.channels == b.channels
            && a.channel_labels == b.channel_labels
    }

    /// Decode the next track from here on. `unplayed`: output frames of the
    /// one before that are not queued yet.
    fn change_track(&mut self, unplayed: u64) {
        let joins = self.next_joins();
        let (Some(s), Some(o)) = (&mut self.session, &self.outputs) else {
            return;
        };
        let Some(Next { track, .. }) = self.next.take() else {
            return;
        };
        let until = o.frames_written() + unplayed;
        info!("{} follows without a pause", track.name());
        let same_album = track.tags().0.same_album(&s.track.tags().0);
        let before = std::mem::replace(&mut s.track, track);
        s.track.played_base = until;
        s.before = Some(Before {
            track: before,
            until,
        });
        // An album keeps the loudness that its songs have to each other.
        if !same_album {
            s.renderer.begin_title();
        }
        if !joins {
            let media = &s.track.media;
            s.resampler = (media.sample_rate != s.out_rate)
                .then(|| Resampler::new(media.sample_rate, s.out_rate, media.channels));
        }
        self.place_session();
        if let (Some(s), false) = (&mut self.session, joins) {
            s.renderer.settle_placement();
        }
    }

    /// The last frame of a track has been played: say what is heard now.
    fn hear_next(&mut self) {
        // A test tone moves the counter.
        if self.tone.is_some() {
            return;
        }
        let (Some(s), Some(o)) = (&mut self.session, &self.outputs) else {
            return;
        };
        let played = o.frames_played();
        if s.before.take_if(|b| b.until <= played).is_none() {
            return;
        }
        let Some(s) = self.session.take() else { return };
        self.introduce(&s.track);
        self.snap.followed = s.track.id.clone().map(|id| Followed {
            id,
            load_seq: self.snap.load_seq,
            track_ends: self.snap.track_ends,
        });
        self.session = Some(s);
    }

    /// Go back to the track that is heard, before what is queued is dropped.
    /// The one that has begun after it has to be opened again.
    fn leave_next(&mut self) {
        let Some(s) = &mut self.session else { return };
        if let Some(before) = s.before.take() {
            s.track = before.track;
            s.resampler = None;
            s.renderer.settle_placement();
        }
    }

    fn play(&mut self) -> Result<(), ControlError> {
        if self.session.is_none() {
            return Err(ControlError::Conflict("no file loaded".into()));
        }
        self.stop_tone();
        let pos = self.current_position().unwrap_or(0);
        let reopened = self.ensure_session_outputs(true);
        if reopened.map_err(|e| self.problem(e))? {
            self.seek(pos);
        }
        if self.session.as_ref().is_some_and(|s| s.at_end) {
            if matches!(
                self.session.as_ref().map(|s| &s.track.source),
                Some(Source::Net(_))
            ) {
                return Err(ControlError::Conflict(
                    "the stream has ended; load it again".into(),
                ));
            }
            self.seek(0);
        }
        // Queue audio before letting the sinks consume, to avoid a startup underrun.
        self.snap.state = PlayState::Playing;
        self.start_output();
        Ok(())
    }

    fn pause(&mut self) {
        if self.snap.state != PlayState::Playing {
            return;
        }
        self.snap.state = PlayState::Paused;
        let Some(o) = &self.outputs else { return };
        o.set_running(false);
        // Network sinks already sent audio stamped for the old timeline, and
        // their speakers will play it. Drop it everywhere (a flush restarts
        // their streams) and requeue from what was heard on resume.
        if o.requeues_after_pause() {
            if let Some(pos) = self.current_position() {
                self.seek(pos);
            }
        }
    }

    fn stop(&mut self) {
        if self.tone.is_some() {
            self.stop_tone();
            return;
        }
        // Halt consumption before rewinding so nothing from the top is played.
        if let Some(o) = &self.outputs {
            o.set_running(false);
        }
        self.snap.state = PlayState::Stopped;
        self.seek(0);
        self.reset_levels();
    }

    fn seek(&mut self, frame: u64) {
        self.leave_next();
        let Some(s) = &mut self.session else {
            return;
        };
        let actual = match s.track.source.seek(frame) {
            Ok(a) => a,
            Err(e) => {
                warn!("seek failed: {e}");
                self.snap.last_error = Some(e.to_string());
                return;
            }
        };
        if let Some(o) = &mut self.outputs {
            // Hold consumption while the rings are flushed and refilled, so
            // the gap is not played (or counted) as an underrun.
            o.set_running(false);
            if !o.flush() {
                // A consumer stalled; fresh sinks guarantee empty rings.
                warn!("output did not flush in time; reopening it");
                self.outputs = None;
                if let Err(e) = self.ensure_session_outputs(false) {
                    self.snap.last_error = Some(e.to_string());
                }
            }
        }

        let played = self.outputs.as_ref().map_or(0, |o| o.frames_played());
        if let Some(o) = &self.outputs {
            o.set_draining(false);
        }
        self.match_session_rate();
        self.bass.reset();
        self.seat.reset();
        let s = self.session.as_mut().unwrap();
        s.track.played_base = played;
        s.track.seek_base = actual;
        s.draining = false;
        s.at_end = false;

        if self.snap.state == PlayState::Playing {
            self.start_output();
        }
    }

    // ===== Test tone and signal plans =====

    fn start_tone(&mut self, speaker: String) -> Result<(), ControlError> {
        let index = self.layout_index(&speaker)?;
        let resume_at = self.prepare_tone()?;
        let channel = self.tone_channel(index, &speaker)?;
        self.begin_tone(Tone {
            speaker: speaker.clone(),
            channel,
            hz: match self.room.get(index) {
                Some(s) if s.is_subwoofer() => SUBWOOFER_TONE_HZ,
                _ => TONE_HZ,
            },
            phase: 0.0,
            resume_at,
            program: None,
        });
        self.snap.test_tone = Some(speaker);
        Ok(())
    }

    fn play_signal(&mut self, plan: SignalPlan) -> Result<(), ControlError> {
        let Some((first, _)) = plan.steps.first().cloned() else {
            return Err(ControlError::Invalid("the signal plan has no steps".into()));
        };
        let indices = plan
            .steps
            .iter()
            .map(|(speaker, _)| self.layout_index(speaker))
            .collect::<Result<Vec<_>, _>>()?;
        let resume_at = self.prepare_tone()?;
        let mut steps = Vec::with_capacity(indices.len());
        for (index, (speaker, start)) in indices.into_iter().zip(&plan.steps) {
            steps.push((self.tone_channel(index, speaker)?, *start));
        }
        let output = self.one_output(plan.steps.iter().map(|(speaker, _)| speaker.as_str()));
        self.begin_tone(Tone {
            speaker: first,
            channel: steps[0].0,
            hz: TONE_HZ,
            phase: 0.0,
            resume_at,
            program: Some(Program {
                signal: plan.signal,
                steps,
                total: plan.total_frames,
                pos: 0,
                played_base: 0,
                output: output.clone(),
            }),
        });
        self.snap.test_tone = None;
        self.snap.measurement = Some(MeasurementProgress {
            played_frames: 0,
            total_frames: plan.total_frames,
            output,
        });
        Ok(())
    }

    /// The output that all of `speakers` play on, if it is one.
    fn one_output<'a>(&self, speakers: impl Iterator<Item = &'a str>) -> Option<String> {
        let o = self.outputs.as_ref()?;
        if o.router.is_none() {
            return Some(o.master().id().to_string());
        }
        let mut outputs = speakers.map(|speaker| {
            let route = self.snap.routes.iter().find(|r| r.speaker_id == speaker)?;
            Some(route.sink_id.as_str())
        });
        let first = outputs.next()??;
        outputs
            .all(|id| id == Some(first))
            .then(|| first.to_string())
    }

    fn layout_index(&self, speaker: &str) -> Result<usize, ControlError> {
        self.layout
            .iter()
            .position(|s| s == speaker)
            .ok_or_else(|| {
                ControlError::NotFound(format!("speaker {speaker} is not in the layout"))
            })
    }

    /// Rate a tone or signal plan prefers: the loaded file's output rate,
    /// else the open outputs'.
    fn tone_rate(&self) -> u32 {
        self.session.as_ref().map_or_else(
            || self.outputs.as_ref().map_or(IDLE_SAMPLE_RATE, |o| o.rate),
            |s| s.out_rate,
        )
    }

    /// Open the outputs for a tone; returns where the loaded file was.
    fn prepare_tone(&mut self) -> Result<Option<u64>, ControlError> {
        if self.snap.state == PlayState::Playing {
            return Err(ControlError::Conflict(
                "pause or stop playback before playing the test tone".into(),
            ));
        }
        let resume_at = match &self.tone {
            Some(t) => t.resume_at,
            None => self.current_position(),
        };
        self.ensure_outputs_at(&[self.tone_rate()])?;
        Ok(resume_at)
    }

    /// The layout's speakers that play on wired outputs of this computer.
    #[cfg(feature = "anc")]
    fn wired_speakers(&mut self) -> Result<Vec<WiredSpeaker>, ControlError> {
        if self.active() {
            return Err(ControlError::Conflict("something plays".into()));
        }
        self.ensure_outputs_at(&[self.tone_rate()])?;
        let Some(o) = &self.outputs else {
            return Ok(Vec::new());
        };
        let wire = |index: usize, id: &str| {
            if o.router.is_none() {
                let channel = self.auto_channels.get(index).copied().flatten()?;
                return (o.routed > 0).then_some((o.master(), channel));
            }
            let route = self.routes.iter().find(|r| r.speaker_id == id)?;
            let sink = o.sinks.iter().find(|s| s.id() == route.sink_id)?;
            Some((sink.as_ref(), route.channel))
        };
        let speakers = self.room.iter().enumerate().filter_map(|(i, speaker)| {
            let (sink, channel) = wire(i, &speaker.id)?;
            let info = sink.info();
            let here = matches!(info.kind, SinkKind::LocalDevice | SinkKind::Null);
            let wired = info
                .local
                .is_some_and(|l| !l.bluetooth && l.use_as == OutputUse::Speakers);
            let overlay = sink.overlay().filter(|o| channel < o.channels())?;
            (here && wired).then(|| WiredSpeaker {
                speaker: speaker.clone(),
                overlay,
                channel,
            })
        });
        let mut speakers: Vec<WiredSpeaker> = speakers.collect();
        if self.room.is_empty() && self.routes.is_empty() && o.routed > 0 {
            // Without a layout, an output's first two channels are stereo.
            let sink = o.master();
            let local = sink.info().local;
            let wired = local.is_some_and(|l| !l.bluetooth && l.use_as == OutputUse::Speakers);
            let sides = [("Left", -30.0), ("Right", 30.0)];
            if let Some(overlay) = sink.overlay().filter(|_| wired) {
                for (channel, (name, azimuth)) in sides.iter().enumerate().take(sink.channels()) {
                    speakers.push(WiredSpeaker {
                        speaker: SpeakerDescriptor::new(*name, *azimuth, 0.0, 2.0),
                        overlay: overlay.clone(),
                        channel,
                    });
                }
            }
        }
        Ok(speakers)
    }

    /// The bed channel for a speaker, if its sink has a channel for it.
    fn tone_channel(&self, index: usize, speaker: &str) -> Result<usize, ControlError> {
        let o = self.outputs.as_ref().unwrap();
        if o.router.is_none() && self.auto_channels.get(index).copied().flatten().is_none() {
            return Err(ControlError::Invalid(format!(
                "speaker {speaker} has no channel on {} ({} channels); route it first",
                o.master().id(),
                o.master().channels()
            )));
        }
        Ok(index)
    }

    fn begin_tone(&mut self, mut tone: Tone) {
        let o = self.outputs.as_mut().unwrap();
        o.set_running(false);
        o.flush();
        o.set_draining(false);
        o.steady = false;
        if let Some(p) = &mut tone.program {
            p.played_base = o.frames_played();
            o.steady = p.output.is_some();
        }
        self.tone = Some(tone);
        self.reset_levels();
        self.start_output();
    }

    fn stop_tone(&mut self) {
        let Some(tone) = self.tone.take() else {
            return;
        };
        self.snap.test_tone = None;
        self.snap.measurement = None;
        if let Some(o) = &mut self.outputs {
            o.steady = false;
            o.set_running(false);
            o.flush();
        }
        self.reset_levels();
        // Put the loaded file back where it was; the tone moved the counter.
        if let Some(pos) = tone.resume_at {
            self.seek(pos);
        }
    }

    // ===== Audio path =====

    /// Decode (or synthesize), render and queue blocks until the target
    /// fill is reached. Returns true if anything was written.
    fn fill(&mut self) -> bool {
        self.fill_until(None)
    }

    /// The outputs want another block: they run low, or a layout switch
    /// still has to fade out.
    fn wants_block(&self) -> bool {
        let Some(o) = &self.outputs else {
            return false;
        };
        match self.fade {
            Fade::Held => false,
            // Behind what is queued already, once there is room for it.
            Fade::Out(_) => {
                let free = o.master().free_frames();
                let room = switch_fade_frames(o.rate).max(2 * BLOCK_FRAMES);
                free >= room.min((o.queued_frames() + free) / 2)
            }
            Fade::None | Fade::In(_) => o.needs_fill(),
        }
    }

    /// `fill`, stopping early at `deadline` (engine clock).
    fn fill_until(&mut self, deadline: Option<i64>) -> bool {
        let mut wrote = false;
        while self.wants_block() && deadline.is_none_or(|d| self.clock.now_ns() < d) {
            let block = if self.tone.is_some() {
                self.tone_block()
            } else {
                let Some((block, end)) = self.decode() else {
                    break;
                };
                let Some(s) = &mut self.session else { break };
                let frames = block.channels.first().map_or(0, Vec::len);
                let volume = self.snap.processing.volume_gain();
                // While the volume changes, the louder one counts.
                let loudest = volume.max(std::mem::replace(&mut self.volume_before, volume));
                s.renderer
                    .set_volume_after(loudest * 10f32.powf(self.lifted_db / 20.0));
                let mut rendered = (frames > 0).then(|| s.renderer.render(block, &self.opts));
                if let Some(r) = &mut rendered {
                    let (gain, lifted_db) = self.lifter.process(r, volume);
                    self.lifted_db = lifted_db;
                    apply_volume(r, &mut self.volume, volume * gain);
                    if let Fade::In(done) = self.fade {
                        let total = switch_fade_frames(r.sample_rate);
                        fade_block(r, done, total, true);
                        let done = done + frames;
                        self.fade = if done < total {
                            Fade::In(done)
                        } else {
                            Fade::None
                        };
                    }
                }
                if let Some(r) = &rendered {
                    self.emit(r);
                    wrote = true;
                }
                if end {
                    self.mark_draining();
                    break;
                }
                continue;
            };
            self.emit(&block);
            wrote = true;
        }

        if wrote {
            self.snap.clipped = self
                .snap
                .output_levels
                .iter()
                .chain(self.snap.input_levels.iter())
                .chain(self.snap.speaker_levels.iter().map(|l| &l.levels))
                .any(|l| l.clipped);
        }
        wrote
    }

    /// The next block for the renderer, and whether it is the last. `None`: a
    /// live input or a network stream has nothing yet.
    fn decode(&mut self) -> Option<(AudioBlock, bool)> {
        let queued = self.outputs.as_ref().map_or(0, |o| o.queued_frames());
        let s = self.session.as_mut().filter(|s| !s.draining)?;
        let downstream =
            (queued as u64 * s.track.media.sample_rate as u64 / s.out_rate.max(1) as u64) as usize;
        let read = s.track.source.read_block(BLOCK_FRAMES, downstream);
        let read = read.unwrap_or_else(|e| {
            warn!("decode failed: {e}");
            self.snap.last_error = Some(e);
            Read::End
        });
        let mut block = match read {
            Read::Wait => return None,
            Read::Block(b) => b,
            Read::End => AudioBlock::silence(s.track.media.channels, 0, s.track.media.sample_rate),
        };

        // Only the last block of a track is shorter.
        let frames = block.frame_len();
        if frames < BLOCK_FRAMES && self.next_joins() {
            let s = self.session.as_ref()?;
            let unplayed = s.resampler.as_ref().map(|r| r.due(frames as u64));
            self.change_track(unplayed.unwrap_or(frames as u64));
            let s = self.session.as_mut()?;
            // If it has nothing yet, or fails, the next call sees to it.
            if let Ok(Read::Block(more)) =
                s.track.source.read_block(BLOCK_FRAMES - frames, downstream)
            {
                for (ch, more) in block.channels.iter_mut().zip(more.channels) {
                    ch.extend(more);
                }
            }
        } else if frames == 0 {
            let s = self.session.as_mut()?;
            if self.next.is_some() && s.before.is_some() {
                // Two songs within what is queued: one change at a time.
                return None;
            }
            // The resampler holds the last few frames back.
            let tail = s.resampler.as_mut().map(|r| r.flush());
            let tail = tail.unwrap_or_else(|| AudioBlock::silence(0, 0, s.out_rate));
            let end = self.next.is_none();
            if !end {
                self.change_track(tail.frame_len() as u64);
            }
            return Some((tail, end));
        }

        measure_into(&block, &mut self.snap.input_levels);
        let s = self.session.as_mut()?;
        let block = match &mut s.resampler {
            Some(r) => r.process(&block),
            None => block,
        };
        Some((block, false))
    }

    fn mark_draining(&mut self) {
        if let Some(s) = &mut self.session {
            s.draining = true;
        }
        if let Some(o) = &mut self.outputs {
            o.end_of_stream();
            o.set_draining(true);
        }
    }

    /// One block of the test tone: a bed with one channel per speaker.
    fn tone_block(&mut self) -> AudioBlock {
        let rate = self.outputs.as_ref().unwrap().rate;
        let width = self.layout.len();
        let tone = self.tone.as_mut().unwrap();
        let mut block = AudioBlock::silence(width, BLOCK_FRAMES, rate);
        if let Some(p) = &mut tone.program {
            let (from, to) = (p.pos, p.pos + BLOCK_FRAMES as u64);
            let len = p.signal.len() as u64;
            for &(ch, start) in &p.steps {
                let (a, b) = (from.max(start), to.min(start + len));
                let Some(dst) = block.channels.get_mut(ch) else {
                    continue;
                };
                for f in a..b {
                    dst[(f - from) as usize] += p.signal[(f - start) as usize];
                }
            }
            p.pos = to;
            return block;
        }
        let step = std::f32::consts::TAU * tone.hz / rate as f32;
        if let Some(ch) = block.channels.get_mut(tone.channel) {
            for x in ch.iter_mut() {
                *x = TONE_AMPLITUDE * tone.phase.sin();
                tone.phase = (tone.phase + step) % std::f32::consts::TAU;
            }
        }
        block
    }

    /// Send one block to the sinks and update the output meters. The block is
    /// the bed, or in auto mode without stereo zones what the auto sink plays.
    fn emit(&mut self, rendered: &AudioBlock) {
        let Some(o) = &mut self.outputs else { return };
        let frames = rendered.frame_len();
        let pts = o.timeline.map_or(0, |t| t.pts(o.emitted));
        let fade_total = switch_fade_frames(o.rate);
        let fading = match self.fade {
            Fade::Out(done) => Some(done),
            _ => None,
        };
        // A test tone or a measuring signal is for the bare speaker.
        let room = if self.tone.is_some() {
            rendered
        } else {
            let bed = match &self.sink_fold {
                Some(fold) => {
                    fold.process(rendered, &mut self.folded);
                    &self.folded
                }
                None => rendered,
            };
            self.bass.process(self.seat.place(bed), &mut self.managed);
            self.seat.align(&mut self.managed);
            &self.managed
        };

        match &mut o.router {
            Some(router) => {
                // A signal plan measures the bare speakers.
                router.set_bypass(self.tone.as_ref().is_some_and(|t| t.program.is_some()));
                router.process(room, &mut o.blocks);
                if let Some(done) = fading {
                    for b in &mut o.blocks {
                        fade_block(b, done, fade_total, false);
                    }
                }
                measure_into(&o.blocks[0], &mut self.snap.output_levels);
                update_speaker_levels(
                    &mut self.snap.speaker_levels,
                    &self.layout,
                    router.speaker_levels(),
                );
                for (sink, block) in o.sinks[..o.routed].iter_mut().zip(&o.blocks) {
                    write_block(sink.as_mut(), block, pts, &mut self.interleaved);
                    tap_block(self.tap.as_ref(), sink.id(), block);
                }
            }
            None if o.routed > 0 => {
                let channels = o.master().channels();
                o.blocks
                    .resize_with(1, || AudioBlock::silence(0, 0, o.rate));
                let fitted = &mut o.blocks[0];
                if self.tone.is_some() || self.sink_fold.is_some() {
                    self.auto_wiring.process(room, fitted);
                } else {
                    fitted.sample_rate = room.sample_rate;
                    fitted.channels.clone_from(&room.channels);
                }
                fitted.channels.resize_with(channels, || vec![0.0; frames]);
                if let Some(done) = fading {
                    fade_block(fitted, done, fade_total, false);
                }
                let fitted = &o.blocks[0];
                measure_into(fitted, &mut self.snap.output_levels);
                let levels: Vec<_> = self
                    .auto_channels
                    .iter()
                    .map(|c| c.and_then(|c| self.snap.output_levels.get(c)).copied())
                    .map(Option::unwrap_or_default)
                    .collect();
                update_speaker_levels(&mut self.snap.speaker_levels, &self.layout, &levels);
                write_block(o.sinks[0].as_mut(), fitted, pts, &mut self.interleaved);
                tap_block(self.tap.as_ref(), o.sinks[0].id(), fitted);
            }
            None => {}
        }
        // Nobody wants a measuring signal in their headphones, nor a second
        // copy of it in the microphone.
        let measuring = self.tone.as_ref().is_some_and(|t| t.program.is_some());
        // Stereo zones carry the whole layout, folded into two channels.
        if o.routed < o.sinks.len() {
            o.zone_mix.process(rendered, &mut o.zone_block);
            if measuring {
                o.zone_block.channels.iter_mut().for_each(|c| c.fill(0.0));
            }
            o.zone_limiter.process(&mut o.zone_block.channels);
            if let Some(done) = fading {
                fade_block(&mut o.zone_block, done, fade_total, false);
            }
            if o.routed == 0 {
                measure_into(&o.zone_block, &mut self.snap.output_levels);
            }
            for sink in &mut o.sinks[o.routed..] {
                write_block(sink.as_mut(), &o.zone_block, pts, &mut self.interleaved);
                tap_block(self.tap.as_ref(), sink.id(), &o.zone_block);
            }
        }
        o.listeners
            .write(rendered, room, pts, &mut self.interleaved, |block| {
                if measuring {
                    block.channels.iter_mut().for_each(|c| c.fill(0.0));
                } else if let Some(done) = fading {
                    fade_block(block, done, fade_total, false);
                }
            });
        if self.tone.is_none() && !self.followers.is_empty() {
            let playing = Arc::new(Playing {
                block: Played {
                    pts_ns: pts,
                    rate: o.rate,
                    volume: self.snap.processing.volume_gain(),
                    boost_db: self.lifted_db,
                    outputs: o.played(),
                },
                untimed: o.untimed(),
            });
            self.followers.retain(|f| {
                !matches!(
                    f.try_send(playing.clone()),
                    Err(TrySendError::Disconnected(_))
                )
            });
        }
        o.emitted += frames as u64;
        if let Some(done) = fading {
            self.fade = if done + frames < fade_total {
                Fade::Out(done + frames)
            } else {
                Fade::Held
            };
        }
        debug_assert!(frames <= BLOCK_FRAMES * 4);
    }

    /// A live input kept capturing while nothing played: play only the newest,
    /// once there is enough of it (bounded, so a dead input cannot hang the
    /// engine). Started with less, it would be sent to network speakers only
    /// just in time, or too late, however early they need it.
    fn await_live(&mut self) {
        if self.tone.is_some() {
            return;
        }
        if let Some(Source::Live(l)) = self.session.as_mut().map(|s| &mut s.track.source) {
            l.reset();
            let give_up = Instant::now() + LIVE_START_WAIT;
            while !l.ready(BLOCK_FRAMES) && Instant::now() < give_up {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    /// Prefill, then let the sinks consume from a scheduled instant, so the
    /// first frame is heard exactly at the timeline's anchor.
    fn start_output(&mut self) {
        self.await_live();
        let Some(o) = &mut self.outputs else { return };
        // Only once: one that never asks for audio must not hold up every start.
        if !std::mem::replace(&mut o.awaited, true) {
            let deadline = Instant::now() + DEVICE_WAKE_WAIT;
            while o.asleep() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        // A device reports its latency from its first callback; one opened
        // a moment ago may not have run yet.
        let deadline = Instant::now() + DEVICE_LATENCY_WAIT;
        while o.latency_unknown() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        o.plan_start();
        let device = o.start.budget_ns;
        let now = self.clock.now_ns();
        // Room for the longer prefill when outputs wait for a slow one.
        let margin = if o.start.waits {
            MIN_START_LEAD_NS
        } else {
            START_MARGIN_NS
        };
        o.started_lead_ns = o.lead_ns();
        let lead = (device.max(o.lead_ns()) + margin).clamp(MIN_START_LEAD_NS, MAX_START_LEAD_NS);
        o.timeline = Some(MediaTimeline::new(now + lead, o.rate));
        o.emitted = 0;

        self.fill_until(Some(now + lead - device - PREFILL_GUARD_NS));

        let Some(o) = &mut self.outputs else { return };
        let start_at = o.timeline.map_or(now, |t| t.anchor_ns) - device;
        let wait = start_at - self.clock.now_ns();
        if wait > 0 {
            std::thread::sleep(Duration::from_nanos(wait as u64));
        }
        // The sleep can overshoot by tens of ms (timer coalescing on macOS,
        // a busy machine). Starting that late is not heard, but the start
        // alignment would skip the late part of the prefill to catch up and
        // leave the rings nearly empty. Move the anchor instead, unless a
        // network sink already holds audio stamped for it.
        let late = self.clock.now_ns() - start_at;
        if late > 0 && o.lead_ns() == 0 {
            if let Some(t) = &mut o.timeline {
                t.anchor_ns += late;
            }
        }
        o.begin_run();
        o.set_running(true);
    }

    /// After end of stream, stop once the master has played everything queued.
    fn check_drained(&mut self) {
        if self.tone.is_some() {
            return;
        }
        let Some(s) = &mut self.session else { return };
        let Some(o) = &mut self.outputs else { return };
        if s.draining && o.played_out(&self.clock) {
            o.set_running(false);
            if let Some(before) = &mut s.before {
                before.until = 0;
                self.hear_next();
            }
            let Some(s) = &mut self.session else { return };
            s.at_end = true;
            self.snap.track_ends += 1;
            self.snap.state = PlayState::Stopped;
            self.reset_levels();
            self.publish(true);
        }
    }

    fn reset_levels(&mut self) {
        self.snap.input_levels.clear();
        self.snap.output_levels.clear();
        self.snap.speaker_levels.clear();
        self.snap.clipped = false;
    }

    fn publish(&mut self, force: bool) {
        if !force && self.last_publish.elapsed() < PUBLISH_INTERVAL {
            return;
        }
        let active = self.active();
        if let (Some(o), true) = (&mut self.outputs, active) {
            o.align(&self.clock);
        }
        self.snap.timeline_error_ms = self
            .outputs
            .as_ref()
            .filter(|_| active)
            .and_then(|o| o.timeline_error_ms(&self.clock));
        self.snap.listeners = self.listener_status();
        match &self.outputs {
            Some(o) => {
                self.snap.sinks = o.status(&self.clock);
                self.snap.added_delay_ms = o.added_delay_ms();
                self.snap.underruns = self.snap.sinks.iter().map(|s| s.underruns).sum();
            }
            None => {
                self.snap.sinks.clear();
                self.snap.added_delay_ms = 0.0;
                self.snap.output_name = None;
            }
        }
        if let (
            Some(Tone {
                program: Some(p), ..
            }),
            Some(o),
        ) = (&self.tone, &self.outputs)
        {
            self.snap.measurement = Some(MeasurementProgress {
                played_frames: o.frames_played().saturating_sub(p.played_base).min(p.total),
                total_frames: p.total,
                output: p.output.clone(),
            });
        }
        if let Some(s) = &self.session {
            let heard = s.heard();
            self.snap.live = match &heard.source {
                Source::Live(l) => {
                    let stats = l.stats();
                    if stats.error.is_some() {
                        self.snap.last_error.clone_from(&stats.error);
                    }
                    Some(LiveStatus {
                        device: l.name().to_string(),
                        stats,
                    })
                }
                Source::File(_) | Source::Net(_) => None,
            };
            self.snap.stream = match &heard.source {
                Source::Net(n) => {
                    (self.snap.tags, self.snap.cover) = n.tags();
                    Some(n.status())
                }
                _ => None,
            };
            (self.snap.next, self.snap.remaining) = match (&s.before, &self.next) {
                (Some(_), _) => (s.track.id.clone(), None),
                (None, next) => {
                    let played = self.outputs.as_ref().map_or(0, |o| o.frames_played());
                    let queued = self.outputs.as_ref().map_or(0, |o| o.queued_frames());
                    let queued = Duration::from_secs_f64(queued as f64 / f64::from(s.out_rate));
                    let left = match self.tone {
                        None => s.track.remaining(played, s.out_rate, queued),
                        Some(_) => None,
                    };
                    (next.as_ref().map(|n| n.id().to_string()), left)
                }
            };
            // The tone moves the master's counter; the file stays put.
            if self.tone.is_none() {
                let played = self.outputs.as_ref().map_or(0, |o| o.frames_played());
                self.snap.position = if s.at_end {
                    s.track
                        .media
                        .total_frames
                        .unwrap_or_else(|| s.position(played))
                } else {
                    s.position(played)
                };
            }
        }
        if let Ok(mut p) = self.published.lock() {
            *p = self.snap.clone();
        }
        self.last_publish = Instant::now();
    }
}

/// Scale `block` by the volume, moving linearly from `*current` to `to`
/// across the block so a change does not click.
fn apply_volume(block: &mut AudioBlock, current: &mut f32, to: f32) {
    let from = *current;
    *current = to;
    if from == 1.0 && to == 1.0 {
        return;
    }
    let frames = block.frame_len().max(1);
    let step = (to - from) / frames as f32;
    for ch in &mut block.channels {
        for (i, x) in ch.iter_mut().enumerate() {
            *x *= from + step * (i + 1) as f32;
        }
    }
}

/// A Bluetooth output used as one speaker carries that one alone.
fn one_speaker_only(routes: &[Route], sink: &SinkInfo) -> Result<(), ControlError> {
    let mut wired = routes.iter().filter(|r| r.sink_id == sink.id);
    let Some(first) = wired.next() else {
        return Ok(());
    };
    let Some(local) = sink.local.filter(|l| l.bluetooth) else {
        return Ok(());
    };
    if local.use_as == OutputUse::StereoZone {
        return Err(ControlError::Invalid(format!(
            "{} is a Bluetooth output and plays a stereo mix of everything: add it to the zones, \
             or choose to use it as one speaker before wiring {} to it",
            sink.id, first.speaker_id
        )));
    }
    match wired.next() {
        Some(second) if local.use_as == OutputUse::OneSpeaker => {
            Err(ControlError::Invalid(format!(
                "{} is used as one speaker: it cannot be both {} and {}",
                sink.id, first.speaker_id, second.speaker_id
            )))
        }
        _ => Ok(()),
    }
}

/// Does content land the same on both rooms? Names, distances and limits do
/// not matter to that.
fn same_places(a: &[SpeakerDescriptor], b: &[SpeakerDescriptor]) -> bool {
    let place = |s: &SpeakerDescriptor| (s.kind, s.azimuth, s.elevation);
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| a.id == b.id && a.label == b.label && place(a) == place(b))
}

fn switch_fade_frames(rate: u32) -> usize {
    (rate as usize * SWITCH_FADE_MS as usize / 1000).max(1)
}

/// Fade `block` in or out along a raised cosine of `total` frames, of which
/// `done` came before it.
fn fade_block(block: &mut AudioBlock, done: usize, total: usize, fade_in: bool) {
    for ch in &mut block.channels {
        for (i, x) in ch.iter_mut().enumerate() {
            let t = ((done + i + 1) as f32 / total as f32).min(1.0);
            let up = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
            *x *= if fade_in { up } else { 1.0 - up };
        }
    }
}

/// Append one written block to the tap, if one is installed.
fn tap_block(tap: Option<&OutputTap>, sink_id: &str, block: &AudioBlock) {
    let Some(mut data) = tap.and_then(|t| t.lock().ok()) else {
        return;
    };
    let index = match data.sinks.iter().position(|(id, _)| id == sink_id) {
        Some(i) => i,
        None => {
            data.sinks.push((sink_id.to_string(), Vec::new()));
            data.sinks.len() - 1
        }
    };
    let channels = &mut data.sinks[index].1;
    if channels.len() < block.channels.len() {
        channels.resize_with(block.channels.len(), Vec::new);
    }
    for (dst, src) in channels.iter_mut().zip(&block.channels) {
        dst.extend_from_slice(src);
    }
}

#[cfg(test)]
mod follow_tests;
#[cfg(test)]
mod tests;
