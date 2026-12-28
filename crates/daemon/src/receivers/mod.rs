// SPDX-License-Identifier: Apache-2.0

//! Receivers: phones and apps send audio, and it becomes the active source.
//!
//! - `GET /api/v1/receivers`: the receivers, who is sending, the policy.
//! - `POST /api/v1/receivers`: set the takeover policy.
//! - `GET|POST /api/v1/receivers/{id}`: one receiver; turn it on or off,
//!   name it, choose its port.
//!
//! Under `/receivers/{id}/pairing`, a receiver that pairs with its senders
//! does so ([`pairing`]).
//!
//! A protocol is a [`Receiver`]: it starts, stops and says how it is doing.
//! When a sender starts, the receiver hands its audio (a network stream or
//! a live input) to [`ReceiverHub::load`], which applies the
//! [`TakeoverPolicy`], loads it into the engine and plays it. The hub
//! remembers the engine's `load_seq`, so [`ReceiverHub::is_active`] turns
//! false as soon as anything else is loaded.
//!
//! Senders cannot give the API token, so receivers are off until the user
//! turns them on, and each listens on a port of its own that never serves
//! the API. (Snapcast does not listen: it connects to its server.) The API's address and token rule (`auth.rs`) stay as they are.
//! The settings are kept in the setup file (`[receivers]`).

pub mod dlna;
pub mod pairing;
mod playout;
pub mod raop;
pub mod sendspin;
pub mod snapcast;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use audio_ninja::artwork::Artwork;
use audio_ninja::live::LiveInput;
use audio_ninja::netstream::NetStream;
use audio_ninja::receiver::{SenderInfo, TakeoverPolicy, TrackInfo};

use crate::audio_engine::{EngineSnapshot, PlayState};
use crate::AppState;

/// The name senders see unless the user picks one.
pub const DEFAULT_NAME: &str = "Audio Ninja";
/// Longest name, in characters.
const MAX_NAME: usize = 64;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// One receiver's settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReceiverConfig {
    pub enabled: bool,
    /// What senders call it; [`DEFAULT_NAME`] if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The port it listens on, or for Snapcast the server's; its own
    /// default if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The IPv4 address it listens on; all of them if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind: Option<Ipv4Addr>,
    /// For Snapcast, the server to play from, `host` or `host:port`; the
    /// first one announced on the network if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// For Sendspin, the id of the server that last played.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_server: Option<String>,
    /// For Sendspin, whether servers that are not paired may play; they may
    /// if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unpaired_access: Option<bool>,
    /// What senders recognise it by after a restart (for DLNA, its UDN; for
    /// AirPlay, its device id).
    /// Made once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

impl ReceiverConfig {
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(DEFAULT_NAME)
    }
}

/// `[receivers]` in the setup file: the policy, and a table per receiver.
/// Tables for receivers this build does not have are kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReceiversConfig {
    #[serde(default)]
    pub policy: TakeoverPolicy,
    #[serde(flatten)]
    pub each: BTreeMap<String, ReceiverConfig>,
}

impl ReceiversConfig {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn get(&self, id: &str) -> ReceiverConfig {
        self.each.get(id).cloned().unwrap_or_default()
    }
}

/// How a running receiver is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Running {
    /// Where it listens.
    pub address: Option<SocketAddr>,
    /// The server it is connected to.
    pub connected_to: Option<SocketAddr>,
    /// Something the user should know, such as not being announced.
    pub warning: Option<String>,
}

/// One way to receive audio.
pub trait Receiver: Send + Sync {
    /// Its id in the API and the setup file.
    fn id(&self) -> &'static str;
    fn label(&self) -> &'static str;
    fn default_port(&self) -> u16;
    /// Whether it connects to a server, which `server` in its settings
    /// names, rather than wait for senders.
    fn connects_out(&self) -> bool {
        false
    }
    /// Start listening. Called only while stopped.
    fn start(&self, state: AppState, config: ReceiverConfig) -> BoxFuture<'_, Result<(), String>>;
    /// Stop listening, and stop what it plays. Does nothing while stopped.
    fn stop(&self) -> BoxFuture<'_, ()>;
    /// `None` while stopped.
    fn running(&self) -> Option<Running>;
    /// How it pairs with senders, if it can.
    fn pairs(&self) -> Option<&dyn pairing::Pairs> {
        None
    }
}

/// What a sender's audio arrives as.
pub enum Audio {
    Stream(NetStream),
    Live(LiveInput),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LoadError {
    /// The policy keeps what is playing.
    Busy,
    /// The sender stopped or moved on while its audio was loading.
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Busy => f.write_str("something else is playing"),
            LoadError::Cancelled => f.write_str("cancelled"),
            LoadError::Failed(e) => f.write_str(e),
        }
    }
}

/// The engine's counters when a sender's audio was loaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loaded {
    pub load_seq: u64,
    pub track_ends: u64,
}

struct Active {
    receiver: &'static str,
    sender: SenderInfo,
    track: TrackInfo,
    artwork: Option<Artwork>,
    loaded: Loaded,
}

impl Active {
    /// Stopped, it stays loaded but nobody is sending.
    fn is_sending(&self, snap: &EngineSnapshot) -> bool {
        self.loaded.load_seq == snap.load_seq && snap.state != PlayState::Stopped
    }
}

/// The receivers and who is sending; one per daemon, in [`AppState`].
pub struct ReceiverHub {
    receivers: Vec<Arc<dyn Receiver>>,
    config: Mutex<ReceiversConfig>,
    /// Why a receiver that should run does not.
    errors: Mutex<BTreeMap<&'static str, String>>,
    active: Mutex<Option<Active>>,
    /// Held while receivers start or stop.
    changing: tokio::sync::Mutex<()>,
    /// Held while a sender's audio is loaded, so two senders take turns.
    loading: tokio::sync::Mutex<()>,
}

impl Default for ReceiverHub {
    fn default() -> Self {
        Self::new()
    }
}

impl ReceiverHub {
    pub fn new() -> Self {
        Self::announced(true)
    }

    /// With every receiver; those found over mDNS announce themselves only
    /// if `mdns`.
    pub fn announced(mdns: bool) -> Self {
        Self::with(vec![
            Arc::new(dlna::DlnaReceiver::new()),
            Arc::new(raop::RaopReceiver::new(mdns)),
            Arc::new(snapcast::SnapcastReceiver::new(mdns)),
            Arc::new(sendspin::SendspinReceiver::new(mdns)),
        ])
    }

    /// With these receivers, all stopped.
    pub fn with(receivers: Vec<Arc<dyn Receiver>>) -> Self {
        Self {
            receivers,
            config: Mutex::default(),
            errors: Mutex::default(),
            active: Mutex::default(),
            changing: Default::default(),
            loading: Default::default(),
        }
    }

    fn find(&self, id: &str) -> Option<&Arc<dyn Receiver>> {
        self.receivers.iter().find(|r| r.id() == id)
    }

    pub fn config(&self) -> ReceiversConfig {
        lock(&self.config).clone()
    }

    /// Take over the saved settings and start what is on. Problems are
    /// returned as warnings, and shown on the receiver.
    pub async fn restore(&self, state: &AppState, cfg: &ReceiversConfig) -> Vec<String> {
        *lock(&self.config) = cfg.clone();
        let mut warnings = Vec::new();
        let _changing = self.changing.lock().await;
        for r in &self.receivers {
            let c = cfg.get(r.id());
            if !c.enabled {
                continue;
            }
            if let Err(e) = self.start(state, r, c).await {
                warnings.push(format!("the {} receiver did not start: {e}", r.label()));
            }
        }
        warnings
    }

    async fn start(
        &self,
        state: &AppState,
        r: &Arc<dyn Receiver>,
        mut config: ReceiverConfig,
    ) -> Result<(), String> {
        if config.identity.is_none() {
            // Kept, so senders see the same device after a restart.
            let identity = uuid::Uuid::new_v4().to_string();
            config.identity = Some(identity.clone());
            let id = r.id().to_string();
            lock(&self.config)
                .each
                .entry(id.clone())
                .or_default()
                .identity = Some(identity.clone());
            state
                .remember(move |c| {
                    c.receivers.each.entry(id).or_default().identity = Some(identity);
                })
                .await;
        }
        let result = r.start(state.clone(), config).await;
        let mut errors = lock(&self.errors);
        match &result {
            Ok(()) => {
                errors.remove(r.id());
            }
            Err(e) => {
                warn!("{} receiver: {e}", r.label());
                errors.insert(r.id(), e.clone());
            }
        }
        result
    }

    /// Keep the server that last played on receiver `id`.
    pub async fn set_last_server(
        &self,
        state: &AppState,
        id: &'static str,
        server: Option<String>,
    ) {
        lock(&self.config)
            .each
            .entry(id.into())
            .or_default()
            .last_server
            .clone_from(&server);
        state
            .remember(move |c| {
                c.receivers.each.entry(id.into()).or_default().last_server = server;
            })
            .await;
    }

    /// Whether `sender` may start now under the policy. Never while the
    /// speakers are being measured.
    pub fn may_start(&self, snap: &EngineSnapshot, id: &str, sender: IpAddr) -> bool {
        if snap.measurement.is_some() {
            return false;
        }
        match lock(&self.config).policy {
            TakeoverPolicy::LastWins => true,
            TakeoverPolicy::KeepPlaying => {
                snap.state != PlayState::Playing
                    || lock(&self.active).as_ref().is_some_and(|a| {
                        a.loaded.load_seq == snap.load_seq
                            && a.receiver == id
                            && a.sender.address == sender
                    })
            }
        }
    }

    /// Whether what `id` loaded last is still what is loaded.
    pub fn is_active(&self, snap: &EngineSnapshot, id: &str) -> bool {
        lock(&self.active)
            .as_ref()
            .is_some_and(|a| a.receiver == id && a.loaded.load_seq == snap.load_seq)
    }

    /// Take in what the sender says is playing now, if what it loaded is
    /// still the active source.
    pub fn update_track(&self, state: &AppState, loaded: &Loaded, track: TrackInfo) {
        if let Some(a) = lock(&self.active).as_mut() {
            if a.loaded == *loaded {
                a.track = track;
            }
        }
        state.events.nudge();
    }

    /// Like [`ReceiverHub::update_track`], for the cover.
    pub fn update_artwork(&self, state: &AppState, loaded: &Loaded, artwork: Option<Artwork>) {
        if let Some(a) = lock(&self.active).as_mut() {
            if a.loaded == *loaded {
                a.artwork = artwork;
            }
        }
        state.events.nudge();
    }

    /// What a sender says is playing or paused, and its cover.
    pub fn playing(&self, snap: &EngineSnapshot) -> Option<(TrackInfo, Option<Artwork>)> {
        lock(&self.active)
            .as_ref()
            .filter(|a| a.is_sending(snap))
            .map(|a| (a.track.clone(), a.artwork.clone()))
    }

    /// Make a sender's audio the active source and play it. `wanted` is
    /// asked before loading and before playing.
    pub async fn load(
        &self,
        state: &AppState,
        receiver: &'static str,
        sender: SenderInfo,
        track: TrackInfo,
        source: Audio,
        wanted: impl Fn() -> bool + Send + 'static,
    ) -> Result<Loaded, LoadError> {
        let _loading = self.loading.lock().await;
        if !wanted() {
            return Err(LoadError::Cancelled);
        }
        let audio = state.engine.read().await.audio();
        if !self.may_start(&audio.snapshot(), receiver, sender.address) {
            return Err(LoadError::Busy);
        }
        let a = audio.clone();
        let loaded = tokio::task::spawn_blocking(move || {
            match source {
                Audio::Stream(s) => a.load_stream(s),
                Audio::Live(l) => a.load_live(l),
            }
            .map_err(LoadError::Failed)?;
            let snap = a.snapshot();
            Ok(Loaded {
                load_seq: snap.load_seq,
                track_ends: snap.track_ends,
            })
        })
        .await
        .map_err(|e| LoadError::Failed(e.to_string()))??;
        info!(
            "Receiving from {} ({receiver}): {}",
            sender.address,
            track.title.as_deref().unwrap_or("untitled")
        );
        *lock(&self.active) = Some(Active {
            receiver,
            sender,
            track,
            artwork: None,
            loaded,
        });
        state
            .engine
            .write()
            .await
            .set_transport_mode(crate::engine::TransportMode::LiveStream);
        if !wanted() {
            state.events.nudge();
            return Err(LoadError::Cancelled);
        }
        let played = tokio::task::spawn_blocking(move || audio.play())
            .await
            .map_err(|e| LoadError::Failed(e.to_string()))?;
        state.events.nudge();
        played.map_err(LoadError::Failed)?;
        Ok(loaded)
    }

    /// What `GET /receivers` and the `receivers` event show.
    pub fn view(&self, snap: &EngineSnapshot) -> ReceiversView {
        let active = lock(&self.active)
            .as_ref()
            .filter(|a| a.is_sending(snap))
            .map(|a| ActiveView {
                receiver: a.receiver,
                sender: a.sender.clone(),
                track: a.track.clone(),
            });
        let config = self.config();
        let errors = lock(&self.errors).clone();
        let receivers = self
            .receivers
            .iter()
            .map(|r| {
                let id = r.id();
                let c = config.get(id);
                let running = r.running();
                let state = match (&running, errors.get(id)) {
                    (Some(_), _) if active.as_ref().is_some_and(|a| a.receiver == id) => {
                        ReceiverState::Active
                    }
                    (Some(_), _) => ReceiverState::Waiting,
                    (None, Some(_)) => ReceiverState::Error,
                    (None, None) => ReceiverState::Off,
                };
                let running = running.unwrap_or_default();
                ReceiverView {
                    id,
                    label: r.label(),
                    enabled: c.enabled,
                    state,
                    name: c.display_name().to_string(),
                    port: c.port.unwrap_or(r.default_port()),
                    address: running.address.map(|a| a.to_string()),
                    server: c.server.clone(),
                    connected_to: running.connected_to.map(|a| a.to_string()),
                    warning: running.warning,
                    last_error: errors.get(id).cloned(),
                    pairing: r.pairs().map(|p| pairing::PairingView {
                        unpaired_access: c.unpaired_access != Some(false),
                        ..p.view()
                    }),
                }
            })
            .collect();
        ReceiversView {
            policy: config.policy,
            active,
            receivers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiverState {
    Off,
    /// On, and nobody is sending.
    Waiting,
    /// What it received is playing or paused.
    Active,
    /// On, but it could not start: see `last_error`.
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ActiveView {
    pub receiver: &'static str,
    pub sender: SenderInfo,
    pub track: TrackInfo,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReceiverView {
    pub id: &'static str,
    pub label: &'static str,
    pub enabled: bool,
    pub state: ReceiverState,
    pub name: String,
    pub port: u16,
    /// Where it listens, while it runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The server it is set to play from (Snapcast); absent if it looks for
    /// one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The server it is connected to now (Snapcast).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connected_to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// How its pairing stands, if it pairs with senders.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairing: Option<pairing::PairingView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReceiversView {
    pub policy: TakeoverPolicy,
    pub active: Option<ActiveView>,
    pub receivers: Vec<ReceiverView>,
}

// ===== API =====

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

async fn view(state: &AppState) -> ReceiversView {
    let snap = state.engine.read().await.audio().snapshot();
    state.receivers.view(&snap)
}

async fn one(state: &AppState, id: &str) -> Result<Json<ReceiverView>, ApiError> {
    view(state)
        .await
        .receivers
        .into_iter()
        .find(|r| r.id == id)
        .map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no receiver {id}")))
}

/// GET /api/v1/receivers - The receivers, who is sending, and the policy
pub async fn list(State(state): State<AppState>) -> Json<ReceiversView> {
    Json(view(&state).await)
}

#[derive(Deserialize)]
pub struct PolicyRequest {
    pub policy: TakeoverPolicy,
}

/// POST /api/v1/receivers - Set what happens when a sender starts while
/// something plays
pub async fn set_policy(
    State(state): State<AppState>,
    Json(req): Json<PolicyRequest>,
) -> Json<ReceiversView> {
    lock(&state.receivers.config).policy = req.policy;
    state
        .remember(move |c| c.receivers.policy = req.policy)
        .await;
    Json(view(&state).await)
}

/// GET /api/v1/receivers/{id} - One receiver
pub async fn get_one(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ReceiverView>, ApiError> {
    one(&state, &id).await
}

#[derive(Deserialize)]
pub struct ReceiverUpdate {
    pub enabled: Option<bool>,
    /// What senders call it.
    pub name: Option<String>,
    pub port: Option<u16>,
    /// The server to play from; empty to look for one.
    pub server: Option<String>,
}

/// `host`, `host:port`, `address`, `[address]` or `[address]:port`.
pub(crate) fn parse_server(server: &str) -> Result<(String, Option<u16>), String> {
    let bad = || format!("{server:?} is not a server's name or address");
    let (host, port) = if let Ok(ip) = server.parse::<IpAddr>() {
        (ip.to_string(), None)
    } else if let Some(rest) = server.strip_prefix('[') {
        let (ip, port) = rest.split_once(']').ok_or_else(bad)?;
        ip.parse::<std::net::Ipv6Addr>().map_err(|_| bad())?;
        (ip.to_string(), port.strip_prefix(':').or(Some(port)))
    } else {
        match server.split_once(':') {
            Some((host, port)) => (host.to_string(), Some(port)),
            None => (server.to_string(), None),
        }
    };
    let port = match port {
        None | Some("") => None,
        Some(p) => Some(p.parse().ok().filter(|p| *p != 0).ok_or_else(bad)?),
    };
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':');
    if host.is_empty() || host.len() > 253 || !host.chars().all(ok) {
        return Err(bad());
    }
    Ok((host, port))
}

/// POST /api/v1/receivers/{id} - Turn a receiver on or off, or change its
/// name, port or server
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ReceiverUpdate>,
) -> Result<Json<ReceiverView>, ApiError> {
    let hub = state.receivers.clone();
    let r = hub
        .find(&id)
        .cloned()
        .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no receiver {id}")))?;
    let name = match req.name.as_deref().map(str::trim) {
        None => None,
        Some(n)
            if n.is_empty() || n.chars().count() > MAX_NAME || n.chars().any(char::is_control) =>
        {
            return Err(error(
                StatusCode::BAD_REQUEST,
                format!("a name is 1-{MAX_NAME} characters"),
            ));
        }
        Some(n) => Some(n.to_string()),
    };
    if req.port == Some(0) {
        return Err(error(StatusCode::BAD_REQUEST, "a port is 1-65535"));
    }
    let server = match req.server.as_deref().map(str::trim) {
        None => None,
        Some(_) if !r.connects_out() => {
            let e = format!("{} waits for senders: it has no server", r.label());
            return Err(error(StatusCode::BAD_REQUEST, e));
        }
        Some("") => Some(None),
        Some(s) => {
            parse_server(s).map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
            Some(Some(s.to_string()))
        }
    };

    let _changing = hub.changing.lock().await;
    let old = hub.config().get(&id);
    let mut new = old.clone();
    new.enabled = req.enabled.unwrap_or(old.enabled);
    new.name = name.or(new.name);
    new.port = req.port.or(new.port);
    new.server = server.unwrap_or(new.server);
    let was_running = r.running().is_some();
    let set = |c: &ReceiverConfig| (c.name.clone(), c.port, c.server.clone());
    let restart = was_running && set(&new) != set(&old);
    if was_running && (!new.enabled || restart) {
        r.stop().await;
    }
    if new.enabled && (!was_running || restart) {
        if let Err(e) = hub.start(&state, &r, new.clone()).await {
            // As it was before the request.
            if restart {
                let _ = hub.start(&state, &r, old).await;
            } else {
                lock(&hub.errors).remove(r.id());
            }
            state.events.nudge();
            return Err(error(StatusCode::CONFLICT, e));
        }
    } else if !new.enabled {
        lock(&hub.errors).remove(r.id());
    }
    // `start` may have made the identity, and `stop` kept the server.
    let now = hub.config().get(&id);
    (new.identity, new.last_server) = (now.identity, now.last_server);
    new.unpaired_access = now.unpaired_access;
    lock(&hub.config).each.insert(id.clone(), new.clone());
    let key = id.clone();
    state
        .remember(move |c| {
            c.receivers.each.insert(key, new);
        })
        .await;
    one(&state, &id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_server_addresses() {
        let p = |s: &str| parse_server(s).ok();
        let some = |h: &str, port| Some((h.to_string(), port));
        assert_eq!(p("music.local"), some("music.local", None));
        assert_eq!(p("192.168.1.5:1705"), some("192.168.1.5", Some(1705)));
        assert_eq!(p("fd00::5"), some("fd00::5", None));
        assert_eq!(p("[fd00::5]:1704"), some("fd00::5", Some(1704)));
        assert_eq!(p("[fd00::5]"), some("fd00::5", None));
        for bad in [
            "", ":1704", "a b", "http://x", "x:0", "x:99999", "x:y", "[x]:1", "x/y",
        ] {
            assert_eq!(p(bad), None, "{bad}");
        }
    }
}
