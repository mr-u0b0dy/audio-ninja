// SPDX-License-Identifier: Apache-2.0

//! Playing what a synchronised server sends (`audio_ninja::receiver::synced`)
//! as the engine's live input: what the Snapcast and Sendspin receivers
//! share.
//!
//! The connection hands over audio shortly before it is heard. When audio
//! starts, it is loaded as the active source, as the takeover policy
//! allows. When it stops, the engine pauses, so that its outputs start
//! again together. When something else is played on Audio Ninja, the
//! server's audio is dropped until it starts again.

use std::future::Future;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use audio_ninja::artwork::Artwork;
use audio_ninja::live::{self, LiveWriter};
use audio_ninja::receiver::synced::{db_to_percent, percent_to_db, Command, Event, Volume};
use audio_ninja::receiver::{SenderInfo, TrackInfo};

use super::raop::raised;
use super::{Audio, LoadError, Loaded};
use crate::audio_engine::{AudioEngineHandle, EngineSnapshot, PlayState};
use crate::processing::VOLUME_RANGE_DB;
use crate::AppState;

/// Audio kept queued in the engine, its outputs included, ms. With what a
/// sound card adds, it is what the connection hands audio over ahead by.
const QUEUE_MS: u32 = 300;
/// How often the engine is looked at.
const LOOK: Duration = Duration::from_millis(100);
/// A volume is saved once it has not moved for this long. The engine shows
/// one that was just set well within it.
const VOLUME_SETTLE: Duration = Duration::from_secs(1);

async fn save_volume(state: AppState, db: f32) {
    state.remember(move |c| c.processing.volume_db = db).await;
}

/// Where the audio goes.
enum Output {
    /// Nowhere yet, or no longer.
    None,
    Loading(JoinHandle<Result<Loaded, LoadError>>),
    Loaded(Loaded),
}

/// One connection's audio, and the engine.
pub(super) struct Playout {
    state: AppState,
    audio: AudioEngineHandle,
    receiver: &'static str,
    sender: SenderInfo,
    track: TrackInfo,
    artwork: Option<Artwork>,
    output: Output,
    writer: Option<LiveWriter>,
    /// Rate and channels of `writer`.
    format: (u32, usize),
    /// No audio is coming.
    halted: bool,
    /// Cleared when what is being loaded is not wanted any more.
    alive: Arc<AtomicBool>,
    /// The volume as the server knows it.
    told: Volume,
    /// One the server set before it played, not to be heard until it does.
    wanted: Option<Volume>,
    /// The volume before the server muted it, and when it did.
    muted_from: Option<(f32, Instant)>,
    /// When the server last set the volume, dB. Not yet saved.
    unsaved: Option<(f32, Instant)>,
}

impl Playout {
    pub(super) async fn new(state: AppState, receiver: &'static str, address: IpAddr) -> Self {
        let audio = state.engine.read().await.audio();
        let told = Volume {
            percent: db_to_percent(audio.snapshot().processing.volume_db),
            muted: false,
        };
        Self {
            state,
            audio,
            receiver,
            sender: SenderInfo {
                address: address.to_canonical(),
                name: None,
            },
            track: TrackInfo::default(),
            artwork: None,
            output: Output::None,
            writer: None,
            format: (0, 0),
            halted: true,
            alive: Arc::default(),
            told,
            wanted: None,
            muted_from: None,
            unsaved: None,
        }
    }

    /// What the volume is set to, for the server.
    pub(super) fn volume(&self) -> Volume {
        self.told
    }

    /// Play what `session` says through `events`, until it ends. When
    /// `closed` turns true it is told to, by dropping `commands`.
    pub(super) async fn run(
        mut self,
        session: impl Future<Output = Result<(), String>>,
        mut events: mpsc::Receiver<Event>,
        commands: mpsc::Sender<Command>,
        mut closed: watch::Receiver<bool>,
    ) -> Result<(), String> {
        let mut commands = Some(commands);
        let mut look = tokio::time::interval(LOOK);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tokio::pin!(session);
        let result = loop {
            tokio::select! {
                r = &mut session => break r,
                Some(e) = events.recv() => self.handle(e),
                _ = look.tick() => {
                    let command = self.look().await;
                    if let (Some(c), Some(tx)) = (command, &commands) {
                        let _ = tx.try_send(c);
                    }
                }
                () = raised(&mut closed), if commands.is_some() => commands = None,
            }
        };
        self.finish().await;
        result
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Start { rate, channels } => {
                self.halted = false;
                self.begin(rate, channels);
            }
            Event::Frames(samples) => {
                if let Some(w) = &mut self.writer {
                    w.push(&samples, self.format.1, |x| x);
                }
            }
            Event::Stop => {
                if let Some(w) = &mut self.writer {
                    w.flush();
                }
                self.halted = true;
                self.hold(&self.audio.snapshot());
            }
            Event::Volume(v) => {
                self.told = v;
                if self.is_ours(&self.audio.snapshot()) {
                    self.apply_volume(v);
                } else {
                    self.wanted = Some(v);
                }
            }
            Event::Track(track) => {
                self.track = track.clone();
                if let Output::Loaded(l) = &self.output {
                    self.state.receivers.update_track(&self.state, l, track);
                }
            }
            Event::Artwork(artwork) => {
                self.artwork = artwork.clone();
                if let Output::Loaded(l) = &self.output {
                    let hub = &self.state.receivers;
                    hub.update_artwork(&self.state, l, artwork);
                }
            }
            Event::Server(name) => self.sender.name = Some(name).filter(|n| !n.is_empty()),
        }
    }

    /// Whether what was loaded for it is still what is loaded.
    fn is_ours(&self, snap: &EngineSnapshot) -> bool {
        matches!(&self.output, Output::Loaded(l) if l.load_seq == snap.load_seq)
    }

    /// Audio starts: load it, or carry on with what is loaded.
    fn begin(&mut self, rate: u32, channels: usize) {
        let same = self.format == (rate, channels);
        if same && matches!(self.output, Output::Loading(_)) {
            return;
        }
        let snap = self.audio.snapshot();
        if same && self.is_ours(&snap) {
            let hub = &self.state.receivers;
            if snap.state != PlayState::Playing
                && hub.may_start(&snap, self.receiver, self.sender.address)
            {
                // Not waited for: it waits for the audio pushed meanwhile.
                let (audio, state) = (self.audio.clone(), self.state.clone());
                tokio::task::spawn_blocking(move || {
                    if let Err(e) = audio.play() {
                        warn!("could not play what a server sends: {e}");
                    }
                    state.events.nudge();
                });
            }
            return;
        }
        // One under way, in another format, is not wanted any more.
        self.alive.store(false, Ordering::Release);
        self.alive = Arc::new(AtomicBool::new(true));
        let name = self.sender.name.as_deref().unwrap_or(self.receiver);
        let (writer, input) = live::channel(name, rate, channels, QUEUE_MS);
        self.writer = Some(writer);
        self.format = (rate, channels);
        let state = self.state.clone();
        let (receiver, sender, track) = (self.receiver, self.sender.clone(), self.track.clone());
        let alive = self.alive.clone();
        self.output = Output::Loading(tokio::spawn(async move {
            let hub = state.receivers.clone();
            let wanted = move || alive.load(Ordering::Acquire);
            hub.load(&state, receiver, sender, track, Audio::Live(input), wanted)
                .await
        }));
    }

    /// Pause the engine while no audio is coming.
    fn hold(&self, snap: &EngineSnapshot) {
        if self.halted && self.is_ours(snap) && snap.state == PlayState::Playing {
            self.audio.pause();
            // Drops what the outputs still hold.
            self.audio.seek(0);
            self.state.events.nudge();
        }
    }

    /// See to what changes slowly: loading, other sources, the volume.
    /// Returns what the server should know.
    async fn look(&mut self) -> Option<Command> {
        if let Output::Loading(task) = &mut self.output {
            if !task.is_finished() {
                return None;
            }
            let result = task
                .await
                .unwrap_or_else(|e| Err(LoadError::Failed(e.to_string())));
            match result {
                Ok(l) => {
                    self.output = Output::Loaded(l);
                    if let Some(v) = self.wanted.take() {
                        self.apply_volume(v);
                    }
                    let track = self.track.clone();
                    let hub = &self.state.receivers;
                    hub.update_track(&self.state, &l, track);
                    hub.update_artwork(&self.state, &l, self.artwork.clone());
                }
                Err(e) => {
                    info!("What {} sends is not played: {e}", self.sender.address);
                    return Some(self.let_go());
                }
            }
        }
        let snap = self.audio.snapshot();
        if matches!(self.output, Output::Loaded(_)) && !self.is_ours(&snap) {
            debug!(
                "something else is played than what {} sends",
                self.sender.address
            );
            return Some(self.let_go());
        }
        self.hold(&snap);
        if let Some((db, _)) = self
            .unsaved
            .take_if(|(_, at)| at.elapsed() >= VOLUME_SETTLE)
        {
            save_volume(self.state.clone(), db).await;
        }
        self.changed_here(&snap)
    }

    fn let_go(&mut self) -> Command {
        self.output = Output::None;
        self.writer = None;
        Command::Leave
    }

    /// The volume, if it was changed on Audio Ninja.
    fn changed_here(&mut self, snap: &EngineSnapshot) -> Option<Command> {
        let just_set = [&self.unsaved, &self.muted_from]
            .iter()
            .any(|v| v.is_some_and(|(_, at)| at.elapsed() < VOLUME_SETTLE));
        if just_set || self.wanted.is_some() {
            return None;
        }
        let db = snap.processing.volume_db;
        if self.muted_from.is_some() {
            if db <= *VOLUME_RANGE_DB.start() {
                return None;
            }
            self.muted_from = None;
        }
        let now = Volume {
            percent: db_to_percent(db),
            muted: false,
        };
        if now == self.told {
            return None;
        }
        self.told = now;
        Some(Command::Volume(now))
    }

    fn set_engine_volume(&self, db: f32) {
        let mut processing = self.audio.snapshot().processing;
        processing.volume_db = db;
        self.audio.set_processing(processing);
        self.state.events.nudge();
    }

    /// Set the engine's volume to what the server asked for.
    fn apply_volume(&mut self, v: Volume) {
        let db = percent_to_db(v.percent);
        if v.muted {
            self.muted_from = Some((db, Instant::now()));
            self.unsaved = None;
            self.set_engine_volume(*VOLUME_RANGE_DB.start());
        } else {
            self.muted_from = None;
            self.unsaved = Some((db, Instant::now()));
            self.set_engine_volume(db);
        }
    }

    /// The connection is gone: stop what it played and unmute.
    async fn finish(mut self) {
        self.alive.store(false, Ordering::Release);
        self.writer = None;
        let loaded = match std::mem::replace(&mut self.output, Output::None) {
            Output::None => None,
            Output::Loaded(l) => Some(l),
            Output::Loading(task) => task.await.ok().and_then(Result::ok),
        };
        let snap = self.audio.snapshot();
        if loaded.is_some_and(|l| l.load_seq == snap.load_seq) {
            self.audio.stop();
        }
        if let Some((db, at)) = self.muted_from {
            // Unless it was turned up here meanwhile.
            let still_muted = snap.processing.volume_db <= *VOLUME_RANGE_DB.start();
            if still_muted || at.elapsed() < VOLUME_SETTLE {
                self.set_engine_volume(db);
            }
        }
        if let Some((db, _)) = self.unsaved {
            save_volume(self.state.clone(), db).await;
        }
        self.state.events.nudge();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutputKind;

    /// A server's cover shows with its track, from before the audio starts
    /// until it takes it away.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_a_servers_cover_shows() {
        let state = AppState::new(OutputKind::Null);
        let audio = state.engine.read().await.audio();
        let cover = Artwork::new(include_bytes!("../../../core/tests/fixtures/cover.png"));
        assert!(cover.is_some());
        let playout = Playout::new(state.clone(), "sendspin", [127, 0, 0, 1].into()).await;
        let (tx, events) = mpsc::channel(64);
        let (commands, _orders) = mpsc::channel(8);
        let (_closing, closed) = watch::channel(false);
        let (end, ended) = tokio::sync::oneshot::channel::<()>();
        let session = async move {
            let _ = ended.await;
            Ok(())
        };
        let run = tokio::spawn(playout.run(session, events, commands, closed));
        let shown = |cover: Option<Artwork>| {
            let (state, audio) = (state.clone(), audio.clone());
            async move {
                let until = Instant::now() + Duration::from_secs(5);
                while state.receivers.playing(&audio.snapshot()).map(|(_, c)| c)
                    != Some(cover.clone())
                {
                    assert!(Instant::now() < until, "never shown: {cover:?}");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        };
        let start = Event::Start {
            rate: 48_000,
            channels: 2,
        };
        for e in [
            Event::Artwork(cover.clone()),
            start,
            Event::Frames(vec![0.0; 96_000]),
        ] {
            tx.send(e).await.unwrap();
        }
        shown(cover.clone()).await;
        tx.send(Event::Artwork(None)).await.unwrap();
        shown(None).await;
        tx.send(Event::Artwork(cover.clone())).await.unwrap();
        shown(cover).await;
        end.send(()).unwrap();
        assert_eq!(run.await.unwrap(), Ok(()));
    }
}
