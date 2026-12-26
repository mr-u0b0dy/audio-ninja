// SPDX-License-Identifier: Apache-2.0

//! The DLNA receiver: Audio Ninja as a UPnP MediaRenderer that music apps
//! find on the network and play to.
//!
//! An app sets a URL (`SetAVTransportURI`) and says `Play`; the URL is
//! fetched by the stream reader (`netstream`) and becomes the active
//! source. The transport state shown to apps follows the engine, so a
//! pause, a volume change or another source chosen elsewhere shows on the
//! phone too. Apps that subscribe get those changes as events (GENA).
//!
//! The HTTP server is its own (default port 49210) and serves nothing but
//! the renderer. UPnP has no passwords, so it is guarded by what it does
//! not do: requests from outside the local network, from web pages (an
//! `Origin` header) or to a host name instead of an address (DNS
//! rebinding) are refused; a URL from another device may not lead back
//! into this computer ([`crate::netstream::HttpConnector::for_sender`]);
//! events go only to the address that subscribed; and bodies and
//! subscriptions are bounded.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderName, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::Router;
use futures_util::future::BoxFuture;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, Notify};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use audio_ninja::netstream::NetState;
use audio_ninja::receiver::dlna::description::{self, Service};
use audio_ninja::receiver::dlna::{
    self as proto, db_to_volume, format_time, parse_time, soap, ssdp, volume_to_db,
    DESCRIPTION_PATH,
};
use audio_ninja::receiver::{is_local_network, SenderInfo, TrackInfo};
use audio_ninja::sink::dlna::http::{self, Url};

use super::{lock, Audio, LoadError, Loaded, Receiver, ReceiverConfig, Running};
use crate::audio_engine::{AudioEngineHandle, EngineSnapshot, PlayState};
use crate::netstream::{check_url, may_fetch_url, open_for_sender};
use crate::now_playing::fetch_cover;
use crate::processing::VOLUME_RANGE_DB;
use crate::AppState;

pub const ID: &str = "dlna";

/// How often the engine is looked at; also the fastest events go out.
const TICK: Duration = Duration::from_millis(200);
/// A volume is saved once it has not moved for this long.
const VOLUME_SETTLE: Duration = Duration::from_secs(1);
/// How long a command waits for the engine to follow it.
const ENGINE_WAIT: Duration = Duration::from_millis(500);
/// Largest control request. Metadata makes them a few KiB.
const MAX_BODY: usize = 256 * 1024;
/// Longest URL and metadata kept.
const MAX_URL: usize = 8 * 1024;
const MAX_METADATA: usize = 64 * 1024;
const MAX_SUBSCRIBERS: usize = 32;
/// Events waiting for one subscriber before it is dropped.
const EVENT_QUEUE: usize = 32;
/// Failed deliveries in a row before a subscriber is dropped.
const MAX_FAILURES: u32 = 3;
const SUBSCRIPTION_SECONDS: std::ops::RangeInclusive<u64> = 60..=1800;

type Fault = soap::Fault;
type Out = Vec<(&'static str, String)>;

/// The receiver: stopped, or one running renderer.
#[derive(Default)]
pub struct DlnaReceiver {
    running: Mutex<Option<Server>>,
    /// Listen for searches here and announce nothing (tests).
    search_on: Option<SocketAddrV4>,
}

struct Server {
    renderer: Arc<Renderer>,
    address: SocketAddr,
    warning: Option<String>,
    advertiser: Option<ssdp::Advertiser>,
    shutdown: Arc<Notify>,
    http: JoinHandle<()>,
    follower: JoinHandle<()>,
}

impl DlnaReceiver {
    pub fn new() -> Self {
        Self::default()
    }

    /// Answer searches sent straight to `addr` instead of joining the SSDP
    /// multicast group.
    pub fn searched_on(addr: SocketAddrV4) -> Self {
        Self {
            search_on: Some(addr),
            ..Self::default()
        }
    }

    /// Where it listens for searches, while it runs and is announced.
    pub fn search_addr(&self) -> Option<SocketAddr> {
        lock(&self.running)
            .as_ref()
            .and_then(|s| s.advertiser.as_ref())
            .map(|a| a.local_addr())
    }

    async fn run(&self, state: AppState, config: ReceiverConfig) -> Result<(), String> {
        let bind = SocketAddrV4::new(
            config.bind.unwrap_or(Ipv4Addr::UNSPECIFIED),
            config.port.unwrap_or(proto::DEFAULT_PORT),
        );
        let listener = tokio::net::TcpListener::bind(bind)
            .await
            .map_err(|e| format!("cannot listen on {bind}: {e}"))?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        let udn = config
            .identity
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        // Before it is announced, so our own search never lists it.
        proto::register_own_udn(&udn);

        let mut ad = ssdp::Config::new(&udn, SocketAddrV4::new(*bind.ip(), address.port()));
        if let Some(listen) = self.search_on {
            ad.listen = listen;
            ad.group = None;
        }
        let started = tokio::task::spawn_blocking(move || ssdp::Advertiser::start(ad)).await;
        let (advertiser, warning) = match started {
            Ok(Ok(a)) => (Some(a), None),
            Ok(Err(e)) => (None, Some(e.to_string())),
            Err(e) => (None, Some(e.to_string())),
        };
        let warning = warning.map(|e| {
            let w = format!("apps cannot find it, because it is not announced (SSDP: {e})");
            warn!("DLNA receiver: {w}");
            w
        });

        let audio = state.engine.read().await.audio();
        let renderer = Arc::new(Renderer {
            state,
            audio,
            udn,
            name: config.display_name().to_string(),
            transport: Mutex::default(),
            subscribers: Mutex::default(),
            changed: Notify::new(),
            stopped: AtomicBool::new(false),
        });
        let shutdown = Arc::new(Notify::new());
        let app = router(renderer.clone());
        let signal = shutdown.clone();
        let http = tokio::spawn(async move {
            let served = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move { signal.notified().await })
            .await;
            if let Err(e) = served {
                warn!("DLNA receiver stopped: {e}");
            }
        });
        let follower = tokio::spawn(renderer.clone().follow());
        info!(
            "DLNA receiver \"{}\" on http://{address}{DESCRIPTION_PATH}: apps on the local \
             network can play to it",
            renderer.name
        );
        *lock(&self.running) = Some(Server {
            renderer,
            address,
            warning,
            advertiser,
            shutdown,
            http,
            follower,
        });
        Ok(())
    }

    async fn halt(&self) {
        let Some(mut s) = lock(&self.running).take() else {
            return;
        };
        s.renderer.stopped.store(true, Ordering::Release);
        s.follower.abort();
        s.renderer.shut_down().await;
        // Says goodbye on the network.
        let advertiser = s.advertiser.take();
        let _ = tokio::task::spawn_blocking(move || drop(advertiser)).await;
        // `notify_one` keeps the signal if the server is not waiting yet.
        s.shutdown.notify_one();
        if tokio::time::timeout(Duration::from_secs(1), &mut s.http)
            .await
            .is_err()
        {
            s.http.abort();
        }
        info!("DLNA receiver stopped");
    }
}

impl Receiver for DlnaReceiver {
    fn id(&self) -> &'static str {
        ID
    }

    fn label(&self) -> &'static str {
        "DLNA / UPnP"
    }

    fn default_port(&self) -> u16 {
        proto::DEFAULT_PORT
    }

    fn start(&self, state: AppState, config: ReceiverConfig) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(self.run(state, config))
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.halt())
    }

    fn running(&self) -> Option<Running> {
        lock(&self.running).as_ref().map(|s| Running {
            address: Some(s.address),
            warning: s.warning.clone(),
            ..Running::default()
        })
    }
}

// ===== Renderer =====

/// `TransportState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    NoMedia,
    Stopped,
    /// Fetching the URL.
    Transitioning,
    Playing,
    Paused,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::NoMedia => "NO_MEDIA_PRESENT",
            Phase::Stopped => "STOPPED",
            Phase::Transitioning => "TRANSITIONING",
            Phase::Playing => "PLAYING",
            Phase::Paused => "PAUSED_PLAYBACK",
        }
    }
}

#[derive(Clone, Debug)]
struct Track {
    url: String,
    metadata: String,
    info: TrackInfo,
    /// Where the sender says the cover is.
    cover: Option<String>,
    /// A radio station: no end, no seeking.
    live: bool,
}

#[derive(Default)]
struct Transport {
    phase: Phase,
    track: Option<Track>,
    /// Why the last track did not play.
    error: Option<String>,
    /// Goes up with every command that changes what should play, so a load
    /// that finishes late is dropped.
    generation: u64,
    /// The engine's counters for what we loaded, while it is still loaded.
    loaded: Option<Loaded>,
    /// Where in the track what is loaded (or loaded next) starts.
    start_ms: u64,
    /// The volume before `SetMute`, in dB.
    muted_from: Option<f32>,
    /// A volume to save, and when it was set.
    unsaved_volume: Option<(f32, Instant)>,
}

impl Transport {
    /// Follow what the engine did on its own: the end of the track, another
    /// source, pause or play pressed elsewhere.
    fn follow(&mut self, snap: &EngineSnapshot) {
        if self.muted_from.is_some() && snap.processing.volume_db > *VOLUME_RANGE_DB.start() {
            // Turned up elsewhere.
            self.muted_from = None;
        }
        if self.phase == Phase::Transitioning {
            return;
        }
        let Some(loaded) = self.loaded else { return };
        if snap.load_seq != loaded.load_seq || snap.track_ends > loaded.track_ends {
            if snap.load_seq == loaded.load_seq
                && snap
                    .stream
                    .as_ref()
                    .is_some_and(|s| s.state == NetState::Failed)
            {
                self.error = snap.stream.as_ref().and_then(|s| s.last_error.clone());
            }
            self.loaded = None;
            self.start_ms = 0;
            self.phase = Phase::Stopped;
            return;
        }
        self.phase = match snap.state {
            PlayState::Playing => Phase::Playing,
            PlayState::Paused => Phase::Paused,
            PlayState::Stopped => Phase::Stopped,
        };
    }

    /// Where in the track playback is.
    fn position_ms(&self, snap: &EngineSnapshot) -> u64 {
        let ours = matches!(self.phase, Phase::Playing | Phase::Paused)
            && self.loaded.is_some_and(|l| l.load_seq == snap.load_seq);
        let played = match (&snap.media, ours) {
            (Some(m), true) => snap.position * 1000 / m.sample_rate.max(1) as u64,
            _ => 0,
        };
        self.start_ms + played
    }

    fn duration(&self) -> String {
        format_time(
            self.track
                .as_ref()
                .and_then(|t| t.info.duration_ms)
                .unwrap_or(0),
        )
    }

    fn actions(&self) -> String {
        let seek = self.track.as_ref().is_some_and(|t| !t.live);
        let mut a = match self.phase {
            Phase::NoMedia => vec![],
            Phase::Stopped => vec!["Play"],
            Phase::Transitioning => vec!["Stop"],
            Phase::Playing => vec!["Pause", "Stop"],
            Phase::Paused => vec!["Play", "Stop"],
        };
        if seek {
            a.push("Seek");
        }
        a.join(",")
    }

    fn url(&self) -> String {
        self.track.as_ref().map_or(String::new(), |t| t.url.clone())
    }

    fn metadata(&self) -> String {
        self.track
            .as_ref()
            .map_or(String::new(), |t| t.metadata.clone())
    }

    fn track_count(&self) -> String {
        u8::from(self.track.is_some()).to_string()
    }

    /// The volume shown: the one before muting while muted.
    fn volume(&self, snap: &EngineSnapshot) -> u8 {
        db_to_volume(self.muted_from.unwrap_or(snap.processing.volume_db))
    }

    /// The state variables AVTransport events.
    fn av_variables(&self) -> Out {
        vec![
            ("TransportState", self.phase.name().into()),
            ("TransportStatus", self.status().into()),
            ("TransportPlaySpeed", "1".into()),
            ("CurrentPlayMode", "NORMAL".into()),
            ("NumberOfTracks", self.track_count()),
            ("CurrentTrack", self.track_count()),
            ("CurrentTrackDuration", self.duration()),
            ("CurrentMediaDuration", self.duration()),
            ("CurrentTrackURI", self.url()),
            ("AVTransportURI", self.url()),
            ("CurrentTrackMetaData", self.metadata()),
            ("AVTransportURIMetaData", self.metadata()),
            ("CurrentTransportActions", self.actions()),
        ]
    }

    fn status(&self) -> &'static str {
        if self.error.is_some() {
            "ERROR_OCCURRED"
        } else {
            "OK"
        }
    }

    /// The state variables RenderingControl events.
    fn rc_variables(&self, snap: &EngineSnapshot) -> Out {
        vec![
            ("Volume", self.volume(snap).to_string()),
            ("Mute", u8::from(self.muted_from.is_some()).to_string()),
        ]
    }
}

struct Renderer {
    state: AppState,
    audio: AudioEngineHandle,
    udn: String,
    name: String,
    transport: Mutex<Transport>,
    subscribers: Mutex<Vec<Subscriber>>,
    /// Something changed that events should tell at once.
    changed: Notify,
    stopped: AtomicBool,
}

impl Renderer {
    /// The engine's state, with the transport caught up to it.
    fn observe(&self) -> (std::sync::MutexGuard<'_, Transport>, EngineSnapshot) {
        let snap = self.audio.snapshot();
        let mut t = lock(&self.transport);
        t.follow(&snap);
        (t, snap)
    }

    /// Wait (bounded) until the engine has left `Playing`, so the next look
    /// does not take a command for undone.
    async fn wait_for_halt(&self) {
        let until = Instant::now() + ENGINE_WAIT;
        while self.audio.snapshot().state == PlayState::Playing && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn may_start(&self, snap: &EngineSnapshot, sender: IpAddr) -> bool {
        self.state.receivers.may_start(snap, ID, sender)
    }

    async fn set_uri(&self, sender: IpAddr, url: String, metadata: String) -> Result<(), Fault> {
        let url = url.trim().to_string();
        if url.is_empty() {
            self.stop().await;
            let mut t = lock(&self.transport);
            t.phase = Phase::NoMedia;
            t.track = None;
            t.error = None;
            return Ok(());
        }
        let ok = url.len() <= MAX_URL
            && check_url(&url).is_ok_and(|u| may_fetch_url(sender, &u))
            && metadata.len() <= MAX_METADATA;
        if !ok {
            debug!("DLNA receiver: refused {url} from {sender}");
            return Err(soap::RESOURCE_NOT_FOUND);
        }
        let halt = {
            let (mut t, snap) = self.observe();
            if !self.may_start(&snap, sender) {
                return Err(soap::CONTENT_BUSY);
            }
            let (info, live) = proto::read_metadata(&metadata);
            t.track = Some(Track {
                url,
                cover: proto::album_art_uri(&metadata),
                metadata,
                info,
                live,
            });
            t.error = None;
            t.start_ms = 0;
            match t.phase {
                // Playing goes on with the new track; `play` sees to it.
                Phase::Playing | Phase::Transitioning => return Ok(()),
                Phase::Paused => {
                    t.phase = Phase::Stopped;
                    t.generation += 1;
                    t.loaded.take().is_some()
                }
                Phase::NoMedia | Phase::Stopped => {
                    t.phase = Phase::Stopped;
                    t.generation += 1;
                    false
                }
            }
        };
        if halt {
            self.audio.stop();
            self.wait_for_halt().await;
        }
        Ok(())
    }

    /// Fetch the track and play it, from `start_ms`.
    fn begin(self: &Arc<Self>, sender: SenderInfo) {
        let (generation, track, start_ms) = {
            let mut t = lock(&self.transport);
            let Some(track) = t.track.clone() else { return };
            t.generation += 1;
            t.phase = Phase::Transitioning;
            t.error = None;
            (t.generation, track, t.start_ms)
        };
        self.changed.notify_one();
        let me = self.clone();
        tokio::spawn(async move {
            let result = me.fetch_and_play(generation, sender, track, start_ms).await;
            let halt = me.fetched(generation, result);
            if halt {
                me.audio.stop();
                me.wait_for_halt().await;
            }
            me.changed.notify_one();
        });
    }

    /// Take in how fetching ended. Whether the engine should stop.
    fn fetched(&self, generation: u64, result: Result<Loaded, LoadError>) -> bool {
        let snap = self.audio.snapshot();
        let ours = |l: &Loaded| l.load_seq == snap.load_seq;
        let mut t = lock(&self.transport);
        if t.generation != generation {
            // A Stop that came while it started: it should not play. (A
            // newer fetch replaces it by itself.)
            return t.phase != Phase::Transitioning && result.as_ref().is_ok_and(ours);
        }
        match result {
            Ok(loaded) => {
                t.loaded = Some(loaded);
                t.phase = Phase::Playing;
                false
            }
            Err(e) => {
                t.phase = Phase::Stopped;
                t.start_ms = 0;
                if e != LoadError::Cancelled {
                    warn!("DLNA receiver: {e}");
                    t.error = Some(e.to_string());
                }
                // The track before this one, if it still plays.
                t.loaded.take().as_ref().is_some_and(ours)
            }
        }
    }

    async fn fetch_and_play(
        self: &Arc<Self>,
        generation: u64,
        sender: SenderInfo,
        track: Track,
        start_ms: u64,
    ) -> Result<Loaded, LoadError> {
        let me = self.clone();
        let wanted = move || {
            !me.stopped.load(Ordering::Acquire) && lock(&me.transport).generation == generation
        };
        let rt = Handle::current();
        let (url, address, live) = (track.url.clone(), sender.address, track.live);
        let stream = tokio::task::spawn_blocking(move || {
            open_for_sender(&url, address, !live, start_ms, rt)
        })
        .await
        .map_err(|e| LoadError::Failed(e.to_string()))?
        .map_err(LoadError::Failed)?;
        let audio = Audio::Stream(stream);
        let hub = &self.state.receivers;
        let loaded = hub
            .load(&self.state, ID, sender, track.info, audio, wanted)
            .await?;
        // The music does not wait for the cover.
        if let Some(cover) = track.cover.filter(|c| c.len() <= MAX_URL) {
            let state = self.state.clone();
            tokio::spawn(async move {
                if let Ok(a) = fetch_cover(&cover, address, &track.url).await {
                    state.receivers.update_artwork(&state, &loaded, Some(a));
                }
            });
        }
        Ok(loaded)
    }

    async fn play(self: &Arc<Self>, sender: SenderInfo) -> Result<(), Fault> {
        let resume = {
            let (t, snap) = self.observe();
            match t.phase {
                Phase::NoMedia => return Err(soap::TRANSITION_NOT_AVAILABLE),
                Phase::Playing | Phase::Transitioning => return Ok(()),
                Phase::Paused | Phase::Stopped => {}
            }
            if !self.may_start(&snap, sender.address) {
                return Err(soap::TRANSPORT_LOCKED);
            }
            t.phase == Phase::Paused && t.loaded.is_some()
        };
        if resume {
            let audio = self.audio.clone();
            let played = tokio::task::spawn_blocking(move || audio.play()).await;
            if matches!(played, Ok(Ok(()))) {
                return Ok(());
            }
        }
        self.begin(sender);
        Ok(())
    }

    async fn pause(&self) -> Result<(), Fault> {
        {
            let (t, _) = self.observe();
            match t.phase {
                Phase::Paused => return Ok(()),
                Phase::Playing if t.loaded.is_some() => {}
                _ => return Err(soap::TRANSITION_NOT_AVAILABLE),
            }
        }
        self.audio.pause();
        self.wait_for_halt().await;
        Ok(())
    }

    /// Stop what we play; leave anything else alone.
    async fn stop(&self) {
        let ours = {
            let (mut t, snap) = self.observe();
            t.generation += 1;
            t.start_ms = 0;
            if t.phase != Phase::NoMedia {
                t.phase = Phase::Stopped;
            }
            t.error = None;
            t.loaded.take().is_some_and(|l| l.load_seq == snap.load_seq)
        };
        if ours {
            self.audio.stop();
            self.wait_for_halt().await;
        }
    }

    async fn seek(
        self: &Arc<Self>,
        sender: SenderInfo,
        unit: &str,
        target: &str,
    ) -> Result<(), Fault> {
        let target_ms = match unit {
            "REL_TIME" | "ABS_TIME" => parse_time(target).ok_or(soap::ILLEGAL_SEEK_TARGET)?,
            "TRACK_NR" if target.trim() == "1" => 0,
            "TRACK_NR" => return Err(soap::ILLEGAL_SEEK_TARGET),
            _ => return Err(soap::SEEK_MODE_NOT_SUPPORTED),
        };
        {
            let (mut t, _) = self.observe();
            let Some(track) = &t.track else {
                return Err(soap::TRANSITION_NOT_AVAILABLE);
            };
            if track.live {
                return Err(soap::SEEK_MODE_NOT_SUPPORTED);
            }
            if track.info.duration_ms.is_some_and(|d| target_ms > d) {
                return Err(soap::ILLEGAL_SEEK_TARGET);
            }
            t.start_ms = target_ms;
            if matches!(t.phase, Phase::Paused | Phase::Stopped) {
                // The next Play fetches it from there.
                t.generation += 1;
                t.loaded = None;
                return Ok(());
            }
        }
        // Playing goes on from there.
        self.begin(sender);
        Ok(())
    }

    fn set_volume_db(&self, db: f32) {
        let mut processing = self.audio.snapshot().processing;
        processing.volume_db = db;
        self.audio.set_processing(processing);
        self.state.events.nudge();
    }

    fn set_volume(&self, volume: u8) {
        let db = volume_to_db(volume);
        let muted = {
            let (mut t, _) = self.observe();
            t.unsaved_volume = Some((db, Instant::now()));
            if t.muted_from.is_some() {
                t.muted_from = Some(db);
            }
            t.muted_from.is_some()
        };
        if !muted {
            self.set_volume_db(db);
        }
    }

    fn set_mute(&self, mute: bool) {
        let db = {
            let (mut t, snap) = self.observe();
            match (mute, t.muted_from) {
                (true, None) => {
                    t.muted_from = Some(snap.processing.volume_db);
                    *VOLUME_RANGE_DB.start()
                }
                (false, Some(db)) => {
                    t.muted_from = None;
                    db
                }
                _ => return,
            }
        };
        self.set_volume_db(db);
    }

    /// Save the volume an app set. Not while muted: a restart should not
    /// come back silent.
    async fn save_volume(&self, db: f32) {
        self.state
            .remember(move |c| c.processing.volume_db = db)
            .await;
    }

    /// Stop playing, unmute, and forget the subscribers.
    async fn shut_down(&self) {
        self.stop().await;
        self.set_mute(false);
        let unsaved = lock(&self.transport).unsaved_volume.take();
        if let Some((db, _)) = unsaved {
            self.save_volume(db).await;
        }
        lock(&self.subscribers).clear();
    }

    /// Follow the engine and send events until aborted.
    async fn follow(self: Arc<Self>) {
        let mut last_av = Out::new();
        let mut last_rc = Out::new();
        loop {
            let _ = tokio::time::timeout(TICK, self.changed.notified()).await;
            let (av, rc, save) = {
                let (mut t, snap) = self.observe();
                let settled = t
                    .unsaved_volume
                    .is_some_and(|(_, at)| at.elapsed() >= VOLUME_SETTLE);
                let save = if settled {
                    t.unsaved_volume.take()
                } else {
                    None
                };
                (t.av_variables(), t.rc_variables(&snap), save)
            };
            if let Some((db, _)) = save {
                self.save_volume(db).await;
            }
            self.tell(Service::AvTransport, &mut last_av, av);
            self.tell(Service::RenderingControl, &mut last_rc, rc);
            let now = Instant::now();
            lock(&self.subscribers).retain(|s| s.expires > now && !s.events.is_closed());
        }
    }

    /// Send subscribers of `service` what differs from `last`.
    fn tell(&self, service: Service, last: &mut Out, now: Out) {
        let changes: Out = now.iter().filter(|v| !last.contains(v)).cloned().collect();
        *last = now;
        if changes.is_empty() {
            return;
        }
        let body = soap::property_set(&[("LastChange", soap::last_change(service, &changes))]);
        // One that is this far behind has stopped listening.
        lock(&self.subscribers)
            .retain(|s| s.service != service || s.events.try_send(body.clone()).is_ok());
    }

    /// The full state, for a new subscriber.
    fn first_event(&self, service: Service) -> String {
        let (t, snap) = self.observe();
        match service {
            Service::AvTransport => {
                soap::property_set(&[("LastChange", soap::last_change(service, &t.av_variables()))])
            }
            Service::RenderingControl => soap::property_set(&[(
                "LastChange",
                soap::last_change(service, &t.rc_variables(&snap)),
            )]),
            Service::ConnectionManager => soap::property_set(&[
                ("SourceProtocolInfo", String::new()),
                ("SinkProtocolInfo", proto::sink_protocol_info()),
                ("CurrentConnectionIDs", "0".into()),
            ]),
        }
    }

    async fn control(
        self: &Arc<Self>,
        service: Service,
        req: &soap::Request,
        sender: SenderInfo,
    ) -> Result<Out, Fault> {
        if service != Service::ConnectionManager && req.arg("InstanceID")?.trim() != "0" {
            return Err(match service {
                Service::RenderingControl => soap::INVALID_INSTANCE_RC,
                _ => soap::INVALID_INSTANCE,
            });
        }
        match service {
            Service::AvTransport => self.av_transport(req, sender).await,
            Service::RenderingControl => self.rendering_control(req),
            Service::ConnectionManager => connection_manager(req),
        }
    }

    async fn av_transport(
        self: &Arc<Self>,
        req: &soap::Request,
        sender: SenderInfo,
    ) -> Result<Out, Fault> {
        const NONE: &str = "NOT_IMPLEMENTED";
        match req.action.as_str() {
            "SetAVTransportURI" => {
                let metadata = req.arg("CurrentURIMetaData").unwrap_or_default();
                self.set_uri(sender.address, req.arg("CurrentURI")?, metadata)
                    .await?;
                let playing = matches!(
                    lock(&self.transport).phase,
                    Phase::Playing | Phase::Transitioning
                );
                if playing {
                    self.begin(sender);
                }
            }
            "Play" => {
                if req.arg("Speed").is_ok_and(|s| s.trim() != "1") {
                    return Err(soap::SPEED_NOT_SUPPORTED);
                }
                self.play(sender).await?;
            }
            "Pause" => self.pause().await?,
            "Stop" => self.stop().await,
            "Seek" => {
                self.seek(sender, req.arg("Unit")?.trim(), &req.arg("Target")?)
                    .await?;
            }
            // One track at a time: there is nothing to move to.
            "Next" | "Previous" => return Err(soap::ILLEGAL_SEEK_TARGET),
            "GetTransportInfo" => {
                let (t, _) = self.observe();
                return Ok(vec![
                    ("CurrentTransportState", t.phase.name().into()),
                    ("CurrentTransportStatus", t.status().into()),
                    ("CurrentSpeed", "1".into()),
                ]);
            }
            "GetPositionInfo" => {
                let (t, snap) = self.observe();
                let at = format_time(t.position_ms(&snap));
                return Ok(vec![
                    ("Track", t.track_count()),
                    ("TrackDuration", t.duration()),
                    ("TrackMetaData", t.metadata()),
                    ("TrackURI", t.url()),
                    ("RelTime", at.clone()),
                    ("AbsTime", at),
                    // "Not implemented", as the specification has it.
                    ("RelCount", i32::MAX.to_string()),
                    ("AbsCount", i32::MAX.to_string()),
                ]);
            }
            "GetMediaInfo" => {
                let (t, _) = self.observe();
                let medium = if t.track.is_some() { "NETWORK" } else { "NONE" };
                return Ok(vec![
                    ("NrTracks", t.track_count()),
                    ("MediaDuration", t.duration()),
                    ("CurrentURI", t.url()),
                    ("CurrentURIMetaData", t.metadata()),
                    ("NextURI", String::new()),
                    ("NextURIMetaData", String::new()),
                    ("PlayMedium", medium.into()),
                    ("RecordMedium", NONE.into()),
                    ("WriteStatus", NONE.into()),
                ]);
            }
            "GetDeviceCapabilities" => {
                return Ok(vec![
                    ("PlayMedia", "NETWORK".into()),
                    ("RecMedia", NONE.into()),
                    ("RecQualityModes", NONE.into()),
                ]);
            }
            "GetTransportSettings" => {
                return Ok(vec![
                    ("PlayMode", "NORMAL".into()),
                    ("RecQualityMode", NONE.into()),
                ]);
            }
            "GetCurrentTransportActions" => {
                return Ok(vec![("Actions", self.observe().0.actions())]);
            }
            _ => return Err(soap::INVALID_ACTION),
        }
        self.changed.notify_one();
        self.state.events.nudge();
        Ok(Out::new())
    }

    fn rendering_control(&self, req: &soap::Request) -> Result<Out, Fault> {
        if req.action.ends_with("Mute") || req.action.ends_with("Volume") {
            let channel = req.arg("Channel")?;
            if channel.trim() != "Master" {
                return Err(soap::INVALID_ARGS);
            }
        }
        match req.action.as_str() {
            "GetVolume" => {
                let (t, snap) = self.observe();
                return Ok(vec![("CurrentVolume", t.volume(&snap).to_string())]);
            }
            "SetVolume" => {
                let v: u8 = req
                    .arg("DesiredVolume")?
                    .trim()
                    .parse()
                    .ok()
                    .filter(|v| *v <= 100)
                    .ok_or(soap::INVALID_ARGS)?;
                self.set_volume(v);
            }
            "GetMute" => {
                let muted = self.observe().0.muted_from.is_some();
                return Ok(vec![("CurrentMute", u8::from(muted).to_string())]);
            }
            "SetMute" => {
                let mute = match req.arg("DesiredMute")?.trim().to_ascii_lowercase().as_str() {
                    "1" | "true" | "yes" => true,
                    "0" | "false" | "no" => false,
                    _ => return Err(soap::INVALID_ARGS),
                };
                self.set_mute(mute);
            }
            "ListPresets" => {
                return Ok(vec![("CurrentPresetNameList", "FactoryDefaults".into())]);
            }
            "SelectPreset" if req.arg("PresetName")?.trim() == "FactoryDefaults" => {}
            "SelectPreset" => return Err(soap::INVALID_NAME),
            _ => return Err(soap::INVALID_ACTION),
        }
        self.changed.notify_one();
        Ok(Out::new())
    }
}

fn connection_manager(req: &soap::Request) -> Result<Out, Fault> {
    match req.action.as_str() {
        "GetProtocolInfo" => Ok(vec![
            ("Source", String::new()),
            ("Sink", proto::sink_protocol_info()),
        ]),
        "GetCurrentConnectionIDs" => Ok(vec![("ConnectionIDs", "0".into())]),
        "GetCurrentConnectionInfo" if req.arg("ConnectionID")?.trim() == "0" => Ok(vec![
            ("RcsID", "0".into()),
            ("AVTransportID", "0".into()),
            ("ProtocolInfo", String::new()),
            ("PeerConnectionManager", String::new()),
            ("PeerConnectionID", "-1".into()),
            ("Direction", "Input".into()),
            ("Status", "OK".into()),
        ]),
        "GetCurrentConnectionInfo" => Err(soap::INVALID_CONNECTION),
        _ => Err(soap::INVALID_ACTION),
    }
}

// ===== Events (GENA) =====

struct Subscriber {
    sid: String,
    service: Service,
    expires: Instant,
    /// To the task that delivers them; closed once it gave up.
    events: mpsc::Sender<String>,
}

/// The first callback URL that is on `peer` itself: events are never sent
/// to a third party.
fn callback_on(peer: IpAddr, header: &str) -> Option<Url> {
    header
        .split('<')
        .filter_map(|s| s.split('>').next())
        .filter_map(|s| Url::parse(s.trim()).ok())
        .find(|u| u.ip().map(|ip| ip.to_canonical()) == Some(peer.to_canonical()))
}

/// Deliver events to one subscriber, in order, until it is dropped or
/// keeps failing.
async fn deliver(callback: Url, sid: String, mut events: mpsc::Receiver<String>) {
    // The answer to SUBSCRIBE should be there before the first event.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut seq = 0u32;
    let mut failures = 0;
    while let Some(body) = events.recv().await {
        let (url, sid) = (callback.clone(), sid.clone());
        let sent = tokio::task::spawn_blocking(move || {
            http::request(
                "NOTIFY",
                &url,
                &[
                    ("Content-Type", "text/xml; charset=\"utf-8\""),
                    ("NT", "upnp:event"),
                    ("NTS", "upnp:propchange"),
                    ("SID", &sid),
                    ("SEQ", &seq.to_string()),
                ],
                &body,
            )
        })
        .await;
        // It wraps to 1: 0 is the first event only.
        seq = seq.checked_add(1).unwrap_or(1);
        match sent {
            Ok(Ok(r)) if r.status < 300 => failures = 0,
            _ => {
                failures += 1;
                if failures >= MAX_FAILURES {
                    debug!("DLNA receiver: {callback} no longer takes events");
                    return;
                }
            }
        }
    }
}

// ===== HTTP =====

fn router(renderer: Arc<Renderer>) -> Router {
    Router::new()
        .route(DESCRIPTION_PATH, get(serve_description))
        .route("/dlna/{service}/scpd.xml", get(serve_scpd))
        .route("/dlna/{service}/control", post(serve_control))
        .route("/dlna/{service}/event", any(serve_event))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(renderer.clone(), guard))
        .with_state(renderer)
}

/// Refuse what is not an app on the local network talking to us directly.
async fn guard(State(r): State<Arc<Renderer>>, request: Request, next: Next) -> Response {
    if r.stopped.load(Ordering::Acquire) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let local = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|ConnectInfo(a)| is_local_network(a.ip()));
    // Web pages send an Origin; a name in Host may have been pointed here.
    let direct = !request.headers().contains_key(header::ORIGIN)
        && request.headers().get(header::HOST).is_none_or(|h| {
            h.to_str().is_ok_and(|h| {
                h.parse::<SocketAddr>().is_ok()
                    || h.trim_matches(['[', ']']).parse::<IpAddr>().is_ok()
            })
        });
    if !local || !direct {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

fn xml(status: StatusCode, body: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "text/xml; charset=\"utf-8\""),
            (HeaderName::from_static("ext"), ""),
        ],
        body,
    )
        .into_response()
}

async fn serve_description(State(r): State<Arc<Renderer>>) -> Response {
    xml(StatusCode::OK, description::device(&r.udn, &r.name))
}

async fn serve_scpd(Path(service): Path<String>) -> Response {
    match Service::from_name(&service) {
        Some(s) => xml(StatusCode::OK, s.scpd()),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_control(
    State(r): State<Arc<Renderer>>,
    Path(service): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let Some(service) = Service::from_name(&service) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let sender = SenderInfo {
        address: peer.ip().to_canonical(),
        name: text("user-agent")
            .map(|n| n.chars().take(100).collect::<String>())
            .filter(|n| !n.is_empty()),
    };
    // A browser cannot send this header to another site without asking
    // first, and nobody here says yes.
    let result = match soap::Request::parse(service, text("soapaction").unwrap_or(""), &body) {
        Ok(req) => r
            .control(service, &req, sender)
            .await
            .map(|out| soap::response(service, &req.action, &out)),
        Err(e) => Err(e),
    };
    match result {
        Ok(body) => xml(StatusCode::OK, body),
        Err(f) => xml(StatusCode::INTERNAL_SERVER_ERROR, soap::fault(&f)),
    }
}

/// SUBSCRIBE (new, or renewing with `SID`) and UNSUBSCRIBE.
async fn serve_event(
    State(r): State<Arc<Renderer>>,
    Path(service): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let Some(service) = Service::from_name(&service) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let sid = text("sid").map(str::trim);
    match method.as_str() {
        "SUBSCRIBE" => {}
        "UNSUBSCRIBE" => {
            let mut subs = lock(&r.subscribers);
            let before = subs.len();
            subs.retain(|s| Some(s.sid.as_str()) != sid);
            return if subs.len() < before {
                StatusCode::OK
            } else {
                StatusCode::PRECONDITION_FAILED
            }
            .into_response();
        }
        _ => return StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
    let seconds = text("timeout")
        .and_then(|t| t.trim().strip_prefix("Second-"))
        .and_then(|t| t.parse::<u64>().ok())
        .unwrap_or(*SUBSCRIPTION_SECONDS.end())
        .clamp(*SUBSCRIPTION_SECONDS.start(), *SUBSCRIPTION_SECONDS.end());
    let expires = Instant::now() + Duration::from_secs(seconds);
    let accepted = |sid: &str| {
        (
            StatusCode::OK,
            [
                (HeaderName::from_static("sid"), sid.to_string()),
                (
                    HeaderName::from_static("timeout"),
                    format!("Second-{seconds}"),
                ),
            ],
        )
            .into_response()
    };
    if let Some(sid) = sid {
        let mut subs = lock(&r.subscribers);
        return match subs
            .iter_mut()
            .find(|s| s.sid == sid && s.service == service)
        {
            Some(s) => {
                s.expires = expires;
                accepted(sid)
            }
            None => StatusCode::PRECONDITION_FAILED.into_response(),
        };
    }
    let callback = text("callback").and_then(|c| callback_on(peer.ip(), c));
    let (Some(callback), Some("upnp:event")) = (callback, text("nt").map(str::trim)) else {
        return StatusCode::PRECONDITION_FAILED.into_response();
    };
    let sid = format!("uuid:{}", uuid::Uuid::new_v4());
    let (events, queue) = mpsc::channel(EVENT_QUEUE);
    let first = r.first_event(service);
    {
        let mut subs = lock(&r.subscribers);
        if subs.len() >= MAX_SUBSCRIBERS {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        let _ = events.try_send(first);
        subs.push(Subscriber {
            sid: sid.clone(),
            service,
            expires,
            events,
        });
    }
    tokio::spawn(deliver(callback, sid.clone(), queue));
    accepted(&sid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_callbacks_only_go_back_to_the_subscriber() {
        let peer: IpAddr = "192.168.1.9".parse().unwrap();
        let on = |h: &str| callback_on(peer, h).map(|u| u.to_string());
        assert_eq!(
            on("<http://192.168.1.9:4000/evt>").as_deref(),
            Some("http://192.168.1.9:4000/evt")
        );
        assert_eq!(
            on("<http://10.0.0.1/x><http://192.168.1.9/y>").as_deref(),
            Some("http://192.168.1.9/y")
        );
        for bad in [
            "",
            "http",
            "<http://192.168.1.10/>",
            "<http://phone.local/>",
            "<https://192.168.1.9/>",
        ] {
            assert_eq!(on(bad), None, "{bad}");
        }
    }

    #[test]
    fn test_transport_follows_the_engine() {
        let mut snap = EngineSnapshot {
            state: PlayState::Playing,
            load_seq: 4,
            track_ends: 2,
            ..Default::default()
        };
        let playing = || Transport {
            phase: Phase::Playing,
            loaded: Some(Loaded {
                load_seq: 4,
                track_ends: 2,
            }),
            start_ms: 500,
            ..Default::default()
        };
        let mut t = playing();
        t.follow(&snap);
        assert_eq!(t.phase, Phase::Playing);
        snap.state = PlayState::Paused;
        t.follow(&snap);
        assert_eq!(t.phase, Phase::Paused, "paused elsewhere");

        // The end of the track, and another source.
        let ended = EngineSnapshot {
            track_ends: 3,
            ..snap.clone()
        };
        let replaced = EngineSnapshot {
            load_seq: 5,
            state: PlayState::Playing,
            ..snap.clone()
        };
        for s in [ended, replaced] {
            let mut t = playing();
            t.follow(&s);
            assert_eq!(t.phase, Phase::Stopped);
            assert_eq!((t.loaded, t.start_ms), (None, 0));
        }

        // Nothing is decided while a track is being fetched.
        t.phase = Phase::Transitioning;
        t.follow(&snap);
        assert_eq!(t.phase, Phase::Transitioning);
    }

    #[test]
    fn test_seek_is_offered_for_tracks_only() {
        let mut t = Transport {
            phase: Phase::Playing,
            track: Some(Track {
                url: "http://h/1.mp3".into(),
                metadata: String::new(),
                info: TrackInfo::default(),
                cover: None,
                live: false,
            }),
            ..Default::default()
        };
        assert_eq!(t.actions(), "Pause,Stop,Seek");
        t.track.as_mut().unwrap().live = true;
        assert_eq!(t.actions(), "Pause,Stop");
    }
}
