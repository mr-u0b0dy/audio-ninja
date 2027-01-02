// SPDX-License-Identifier: Apache-2.0

//! Live events over a WebSocket at `GET /api/v1/events`, so clients stop
//! polling.
//!
//! A sampler task reads the state the engine already publishes (the
//! [`EngineSnapshot`](crate::audio_engine::EngineSnapshot)), the calibration
//! status and the stored setup every [`TICK`], compares each topic with what
//! it sent last, and broadcasts what changed. Handlers that change transport
//! state call [`EventHub::nudge`] so the change goes out at once. Nothing
//! here touches the audio thread: it only clones the snapshot.
//!
//! The sampler runs only while a client is connected. Every event carries a
//! daemon-wide `seq` that only goes up; a client that subscribes is sent the
//! latest event of each topic it picked (the current state), then live
//! events.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{broadcast, Notify};

use crate::audio_engine::PlayState;
use crate::AppState;

/// How often the sampler looks at the engine while clients are connected.
pub const TICK: Duration = Duration::from_millis(50);
/// Fastest position updates while playing (4 Hz).
pub const POSITION_INTERVAL: Duration = Duration::from_millis(250);
/// Meter rate a client gets unless it asks for another.
pub const DEFAULT_METER_HZ: u32 = 10;
/// Fastest meter rate a client can ask for.
pub const MAX_METER_HZ: u32 = 20;
/// Events a slow client may fall behind by before it is told it lagged.
const CHANNEL_CAPACITY: usize = 256;
/// Most clients connected at once; more get `503`.
pub const MAX_CLIENTS: usize = 64;
/// Largest message a client may send (a subscribe message is tiny).
const MAX_CLIENT_MESSAGE: usize = 4096;
/// A `heartbeat` goes to each client this often, so a client can tell a
/// dead connection from a quiet one.
pub const HEARTBEAT: Duration = Duration::from_secs(15);

/// What a client can subscribe to. The name is also the event's `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// Play state, file or live input, media, mode, last error.
    Transport,
    /// Playback position, at most 4 Hz while playing.
    Position,
    /// Levels, at the client's `meter_hz`. Not subscribed by default.
    Meters,
    /// Open sinks, the default sink, and the batteries of speakers.
    Sinks,
    /// Layout speakers, active saved layout, routes, test tone, discovered speakers.
    Speakers,
    /// Where the listener sits, and the saved seats.
    Seats,
    /// Calibration progress and results.
    Calibration,
    /// Where the speakers stand: progress and suggestions.
    Placement,
    /// Processing settings and the stored setup.
    Config,
    /// The play queue.
    Queue,
    /// The names of the saved playlists.
    Playlists,
    /// What phones and apps can send to, and who is sending.
    Receivers,
    /// Title, artist, album and cover of what is loaded.
    NowPlaying,
    /// Whether a newer version is out.
    Updates,
}

impl Topic {
    pub const ALL: [Topic; 14] = [
        Topic::Transport,
        Topic::Position,
        Topic::Meters,
        Topic::Sinks,
        Topic::Speakers,
        Topic::Seats,
        Topic::Calibration,
        Topic::Placement,
        Topic::Config,
        Topic::Queue,
        Topic::Playlists,
        Topic::Receivers,
        Topic::NowPlaying,
        Topic::Updates,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Topic::Transport => "transport",
            Topic::Position => "position",
            Topic::Meters => "meters",
            Topic::Sinks => "sinks",
            Topic::Speakers => "speakers",
            Topic::Seats => "seats",
            Topic::Calibration => "calibration",
            Topic::Placement => "placement",
            Topic::Config => "config",
            Topic::Queue => "queue",
            Topic::Playlists => "playlists",
            Topic::Receivers => "receivers",
            Topic::NowPlaying => "now_playing",
            Topic::Updates => "updates",
        }
    }

    pub fn parse(s: &str) -> Option<Topic> {
        Topic::ALL.into_iter().find(|t| t.name() == s)
    }

    /// Topics a client gets when it doesn't choose: all but meters.
    pub fn defaults() -> Vec<Topic> {
        Topic::ALL
            .into_iter()
            .filter(|t| *t != Topic::Meters)
            .collect()
    }

    /// Whether the latest event is kept for clients that subscribe later.
    /// Meters go stale at once, so they are not.
    fn is_state(self) -> bool {
        self != Topic::Meters
    }
}

/// One published event, serialised once for every client.
#[derive(Debug)]
pub struct Event {
    pub topic: Topic,
    pub seq: u64,
    pub json: String,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn envelope(kind: &str, seq: u64, data: Value) -> String {
    json!({ "type": kind, "seq": seq, "ts_ms": now_ms(), "data": data }).to_string()
}

/// The broadcast channel, the latest state of each topic, and the sampler's
/// on/off switch. One per daemon, in [`AppState`].
pub struct EventHub {
    tx: broadcast::Sender<Arc<Event>>,
    seq: AtomicU64,
    /// Latest event per state topic. Also the lock that keeps `seq` in
    /// broadcast order.
    latest: Mutex<HashMap<Topic, Arc<Event>>>,
    wake: Notify,
    sampler_running: AtomicBool,
    /// Clients subscribed to meters; the sampler reads levels only if > 0.
    meter_clients: AtomicUsize,
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}

impl EventHub {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(CHANNEL_CAPACITY);
        Self {
            tx,
            seq: AtomicU64::new(0),
            latest: Mutex::new(HashMap::new()),
            wake: Notify::new(),
            sampler_running: AtomicBool::new(false),
            meter_clients: AtomicUsize::new(0),
        }
    }

    /// Publish `data` under `topic` and return the event.
    pub fn publish(&self, topic: Topic, data: Value) -> Arc<Event> {
        let mut latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let event = Arc::new(Event {
            topic,
            seq,
            json: envelope(topic.name(), seq, data),
        });
        if topic.is_state() {
            latest.insert(topic, event.clone());
        }
        // No receivers is fine: nobody is listening.
        let _ = self.tx.send(event.clone());
        event
    }

    /// Ask the sampler to look now rather than at its next tick. Cheap;
    /// does nothing when no client is connected.
    pub fn nudge(&self) {
        if self.sampler_running.load(Ordering::Relaxed) {
            self.wake.notify_one();
        }
    }

    /// The `seq` of the last event published.
    pub fn current_seq(&self) -> u64 {
        self.seq.load(Ordering::Relaxed)
    }

    /// Connected clients.
    pub fn clients(&self) -> usize {
        self.tx.receiver_count()
    }

    /// Latest event of each of `topics`, oldest first.
    fn latest_for(&self, topics: &[Topic]) -> Vec<Arc<Event>> {
        let latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<Arc<Event>> = topics
            .iter()
            .filter_map(|t| latest.get(t).cloned())
            .collect();
        out.sort_by_key(|e| e.seq);
        out
    }

    /// Follow the events from inside the daemon, as a WebSocket client does
    /// from outside. The sampler runs until the receiver is dropped.
    pub fn subscribe(&self, state: &AppState) -> broadcast::Receiver<Arc<Event>> {
        let rx = self.tx.subscribe();
        self.ensure_sampler(state);
        rx
    }

    /// Start the sampler unless it is running.
    fn ensure_sampler(&self, state: &AppState) {
        if self
            .sampler_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            tokio::spawn(run_sampler(state.clone()));
        }
    }
}

// ===== Sampler =====

/// What the sampler last sent, per topic, to compare against.
#[derive(Default)]
struct Sent {
    keys: HashMap<Topic, Value>,
    /// What the last position event said, and when it went out.
    position: Option<(Value, Instant)>,
    meters_at: Option<Instant>,
}

async fn run_sampler(state: AppState) {
    let hub = state.events.clone();
    let mut sent = Sent::default();
    loop {
        if hub.clients() == 0 {
            // Forget the state so the next client gets fresh events, then
            // stop, unless a client arrived meanwhile.
            hub.latest.lock().unwrap_or_else(|e| e.into_inner()).clear();
            hub.sampler_running.store(false, Ordering::Release);
            if hub.clients() > 0
                && hub
                    .sampler_running
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                sent = Sent::default();
                continue;
            }
            return;
        }
        sample(&state, &mut sent).await;
        tokio::select! {
            _ = tokio::time::sleep(TICK) => {}
            _ = hub.wake.notified() => {}
        }
    }
}

/// Publish `data` under `topic` if `key` differs from what was sent last.
fn publish_if_changed(hub: &EventHub, sent: &mut Sent, topic: Topic, key: Value, data: Value) {
    if sent.keys.get(&topic) != Some(&key) {
        sent.keys.insert(topic, key);
        hub.publish(topic, data);
    }
}

fn without(mut v: Value, fields: &[&str]) -> Value {
    if let Some(obj) = v.as_object_mut() {
        for f in fields {
            obj.remove(*f);
        }
    }
    v
}

async fn sample(state: &AppState, sent: &mut Sent) {
    let hub = &state.events;
    let snap = state.engine.read().await.audio().snapshot();
    let now = Instant::now();

    // Transport: everything but the fields that move on their own.
    let transport = crate::api::playback_status_view(&snap);
    // Position and timeline error go out as `position` events.
    let key = without(
        transport.clone(),
        &["position", "timeline_error_ms", "live", "stream"],
    );
    // A live input's stats move all the time; its device and whether noise is
    // taken out of it are what matters.
    // A stream's buffer level and underrun count move too; its state and
    // title are what matter.
    let stream_key = snap.stream.as_ref().map(|s| {
        json!({ "url": s.url, "state": s.state, "title": s.title, "station": s.station,
                "reconnects": s.reconnects, "last_error": s.last_error })
    });
    // An item that repeats without a pause looks the same, and starts again.
    let key = json!({
        "t": key,
        "load": snap.load_seq,
        "live": snap.live.as_ref().map(|l| {
            (&l.device, l.stats.noise_reduction.as_ref().map(|n| n.level))
        }),
        "stream": stream_key,
    });
    publish_if_changed(hub, sent, Topic::Transport, key, transport);

    // Position: at most 4 Hz while playing; at once when it stops, or when
    // the state or media changes at the same frame.
    let media = snap.media.as_ref();
    let position = json!({
        "position": snap.position,
        "total_samples": media.and_then(|m| m.total_frames).unwrap_or(0),
        "sample_rate": media.map(|m| m.sample_rate).unwrap_or(48000),
        "transport_state": snap.state,
        "timeline_error_ms": snap.timeline_error_ms,
        "underruns": snap.underruns,
    });
    let key = without(position.clone(), &["timeline_error_ms"]);
    let last = sent.position.as_ref().map(|(k, _)| k);
    let changed = last != Some(&key);
    let only_moved = last.is_some_and(|k| {
        without(k.clone(), &["position", "underruns"])
            == without(key.clone(), &["position", "underruns"])
    });
    let due = sent
        .position
        .as_ref()
        .is_none_or(|(_, at)| now.duration_since(*at) >= POSITION_INTERVAL);
    let playing = snap.state == PlayState::Playing;
    if changed && (due || !playing || !only_moved) {
        sent.position = Some((key, now));
        hub.publish(Topic::Position, position);
    }

    // Meters: at the fastest rate any client takes; each client thins them
    // to its own rate.
    let meter_due = sent.meters_at.is_none_or(|at| {
        now.duration_since(at) >= Duration::from_millis(1000 / MAX_METER_HZ as u64)
    });
    if hub.meter_clients.load(Ordering::Relaxed) > 0 && meter_due {
        sent.meters_at = Some(now);
        hub.publish(Topic::Meters, crate::api::audio_levels_view(&snap));
    }

    // Sinks: which are open and how, not their counters.
    let active: Vec<Value> = snap
        .sinks
        .iter()
        .map(|s| json!({ "id": s.id, "channels": s.channels, "master": s.master }))
        .collect();
    let listeners: Vec<Value> = snap
        .listeners
        .iter()
        .map(|l| {
            json!({
                "id": l.id,
                "name": l.name,
                "mode": l.mode,
                "facing": l.facing,
                "problem": l.problem,
            })
        })
        .collect();
    let batteries = crate::batteries::known();
    let mut sinks = json!({
        "default_sink": snap.default_sink,
        "active": active,
        "listeners": listeners,
        "batteries": crate::batteries::charges(&batteries),
    });
    let key = sinks.clone();
    sinks["batteries"] = json!(batteries);
    publish_if_changed(hub, sent, Topic::Sinks, key, sinks);

    // Speakers.
    let discovered: Vec<Value> = crate::speakers::known(&snap)
        .into_iter()
        .map(|s| json!({ "id": s.id, "name": s.name, "online": s.online, "kind": s.kind }))
        .collect();
    let speakers = json!({
        "layout_speakers": snap.layout_speakers,
        "active_layout": state.layouts.library().active(),
        "routing_mode": snap.routing_mode(),
        "routes": snap.routes,
        "test_tone": snap.test_tone,
        "discovered": discovered,
    });
    publish_if_changed(hub, sent, Topic::Speakers, speakers.clone(), speakers);

    let seats = serde_json::to_value(crate::seats::view(state).await).unwrap_or(Value::Null);
    publish_if_changed(hub, sent, Topic::Seats, seats.clone(), seats);

    // Calibration and placement: progress in 1 % steps, the microphone in
    // 1 dB steps.
    let coarse = |run: &mut Value| {
        if let Some(p) = run.get_mut("progress") {
            *p = json!((p.as_f64().unwrap_or(0.0) * 100.0).round());
        }
        for level in ["/mic/level_db", "/mic/noise_db"] {
            if let Some(v) = run.pointer_mut(level).filter(|v| v.is_number()) {
                *v = json!(v.as_f64().unwrap_or(0.0).round());
            }
        }
    };
    let cal = serde_json::to_value(state.calibration.status()).unwrap_or(Value::Null);
    let mut key = cal.clone();
    coarse(&mut key);
    publish_if_changed(hub, sent, Topic::Calibration, key, cal);
    let placement = crate::placement::current(state).await;
    let placement = serde_json::to_value(placement).unwrap_or(Value::Null);
    let mut key = placement.clone();
    coarse(&mut key["run"]);
    publish_if_changed(hub, sent, Topic::Placement, key, placement);

    // Config: processing (live) and the stored setup, if any.
    let stored = state
        .config_view()
        .and_then(|v| serde_json::to_value(v).ok());
    let config = json!({
        "processing": snap.processing,
        "ears": state.ears.view(),
        "bass": snap.bass,
        "stored": stored,
    });
    publish_if_changed(hub, sent, Topic::Config, config.clone(), config);

    // Queue: the items and the current one.
    let queue = serde_json::to_value(state.queue.view()).unwrap_or(Value::Null);
    publish_if_changed(hub, sent, Topic::Queue, queue.clone(), queue);

    // Playlists: their names and sizes. What is in one is asked for.
    let playlists = serde_json::to_value(state.playlists.view()).unwrap_or(Value::Null);
    publish_if_changed(hub, sent, Topic::Playlists, playlists.clone(), playlists);

    // Receivers: which are on, and who is sending.
    let receivers = serde_json::to_value(state.receivers.view(&snap)).unwrap_or(Value::Null);
    publish_if_changed(hub, sent, Topic::Receivers, receivers.clone(), receivers);

    // Now playing: what to call it, and where its cover is.
    let (now, _) = crate::now_playing::now_playing(state, &snap);
    let now = serde_json::to_value(now).unwrap_or(Value::Null);
    publish_if_changed(hub, sent, Topic::NowPlaying, now.clone(), now);

    // Updates: what the last check found.
    let updates = serde_json::to_value(state.updates.view()).unwrap_or(Value::Null);
    publish_if_changed(hub, sent, Topic::Updates, updates.clone(), updates);
}

// ===== WebSocket =====

/// `?topics=transport,meters&meter_hz=10`
#[derive(Debug, Default, Deserialize)]
pub struct EventsQuery {
    topics: Option<String>,
    meter_hz: Option<u32>,
}

/// What a client sends to change its subscription.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Subscribe {
        topics: Vec<String>,
        meter_hz: Option<u32>,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Subscription {
    topics: Vec<Topic>,
    meter_hz: u32,
}

impl Subscription {
    fn new(topics: Option<&[String]>, meter_hz: Option<u32>) -> Result<Self, String> {
        let topics = match topics {
            None => Topic::defaults(),
            Some(names) if names.len() > 2 * Topic::ALL.len() => {
                return Err(format!("too many topics ({})", names.len()));
            }
            Some(names) => {
                let mut out = Vec::new();
                for n in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
                    let t = Topic::parse(n).ok_or_else(|| {
                        format!(
                            "unknown topic {n:?}; topics are {}",
                            Topic::ALL.map(Topic::name).join(", ")
                        )
                    })?;
                    if !out.contains(&t) {
                        out.push(t);
                    }
                }
                out
            }
        };
        let meter_hz = match meter_hz {
            None => DEFAULT_METER_HZ,
            Some(hz) if (1..=MAX_METER_HZ).contains(&hz) => hz,
            Some(hz) => return Err(format!("meter_hz {hz} is out of range 1-{MAX_METER_HZ}")),
        };
        Ok(Self { topics, meter_hz })
    }

    fn wants(&self, topic: Topic) -> bool {
        self.topics.contains(&topic)
    }

    fn meter_interval(&self) -> Duration {
        Duration::from_millis(1000 / self.meter_hz as u64)
    }

    fn describe(&self) -> Value {
        json!({
            "topics": self.topics.iter().map(|t| t.name()).collect::<Vec<_>>(),
            "meter_hz": self.meter_hz,
        })
    }
}

/// Counts this client in `meter_clients` while it takes meters.
struct MeterGuard<'a> {
    hub: &'a EventHub,
    counted: bool,
}

impl MeterGuard<'_> {
    fn set(&mut self, on: bool) {
        if on && !self.counted {
            self.hub.meter_clients.fetch_add(1, Ordering::Relaxed);
        } else if !on && self.counted {
            self.hub.meter_clients.fetch_sub(1, Ordering::Relaxed);
        }
        self.counted = on;
    }
}

impl Drop for MeterGuard<'_> {
    fn drop(&mut self) {
        self.set(false);
    }
}

/// GET /api/v1/events - Upgrade to a WebSocket of live events
pub async fn events_ws(
    State(state): State<AppState>,
    Query(q): Query<EventsQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let names: Option<Vec<String>> = q
        .topics
        .as_deref()
        .map(|t| t.split(',').map(str::to_string).collect());
    let sub = match Subscription::new(names.as_deref(), q.meter_hz) {
        Ok(sub) => sub,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    };
    if state.events.clients() >= MAX_CLIENTS {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": format!("too many event clients (at most {MAX_CLIENTS})") })),
        )
            .into_response();
    }
    // A browser that sent its token as a `bearer.<token>` subprotocol (see
    // auth.rs) drops the connection unless the server picks a protocol it
    // offered, so pick that one.
    let ws = match bearer_protocol(&headers) {
        Some(p) => ws.protocols([p]),
        None => ws,
    };
    ws.max_message_size(MAX_CLIENT_MESSAGE)
        .max_frame_size(MAX_CLIENT_MESSAGE)
        .on_upgrade(move |socket| client(state, socket, sub))
}

/// The `bearer.<token>` entry a client offered in `Sec-WebSocket-Protocol`.
fn bearer_protocol(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .find(|p| p.starts_with("bearer."))
        .map(str::to_string)
}

async fn send_text(socket: &mut WebSocket, text: &str) -> bool {
    socket
        .send(Message::Text(text.to_string().into()))
        .await
        .is_ok()
}

/// Send the latest state of `topics`, noting in `sent` the `seq` sent per
/// topic. Returns false if the client is gone.
async fn send_latest(
    hub: &EventHub,
    socket: &mut WebSocket,
    topics: &[Topic],
    sent: &mut HashMap<Topic, u64>,
) -> bool {
    for ev in hub.latest_for(topics) {
        if !send_text(socket, &ev.json).await {
            return false;
        }
        sent.insert(ev.topic, ev.seq);
    }
    true
}

async fn client(state: AppState, mut socket: WebSocket, mut sub: Subscription) {
    let hub = state.events.clone();
    // Subscribe before reading the latest state so nothing falls between.
    let mut rx = hub.tx.subscribe();
    hub.ensure_sampler(&state);
    let mut meters = MeterGuard {
        hub: &hub,
        counted: false,
    };
    meters.set(sub.wants(Topic::Meters));

    let hello = envelope(
        "hello",
        hub.current_seq(),
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "topics": Topic::ALL.map(Topic::name),
            "subscribed": sub.describe()["topics"],
            "meter_hz": sub.meter_hz,
        }),
    );
    if !send_text(&mut socket, &hello).await {
        return;
    }
    // Per topic, live events at or below this were already sent as state.
    let mut sent_up_to: HashMap<Topic, u64> = HashMap::new();
    if !send_latest(&hub, &mut socket, &sub.topics, &mut sent_up_to).await {
        return;
    }
    let mut next_meter: Option<Instant> = None;
    let mut heartbeat =
        tokio::time::interval_at(tokio::time::Instant::now() + HEARTBEAT, HEARTBEAT);

    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                let beat = envelope("heartbeat", hub.current_seq(), json!({}));
                if !send_text(&mut socket, &beat).await {
                    break;
                }
            }
            msg = socket.recv() => {
                let text = match msg {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => continue,
                };
                let parsed = serde_json::from_str::<ClientMessage>(&text)
                    .map_err(|e| format!("cannot read message: {e}"))
                    .and_then(|ClientMessage::Subscribe { topics, meter_hz }| {
                        Subscription::new(Some(&topics), meter_hz)
                    });
                match parsed {
                    Ok(new) => {
                        let added: Vec<Topic> = new
                            .topics
                            .iter()
                            .copied()
                            .filter(|t| !sub.wants(*t))
                            .collect();
                        sub = new;
                        next_meter = None;
                        meters.set(sub.wants(Topic::Meters));
                        let reply = envelope("subscribed", hub.current_seq(), sub.describe());
                        if !send_text(&mut socket, &reply).await {
                            break;
                        }
                        if !send_latest(&hub, &mut socket, &added, &mut sent_up_to).await {
                            break;
                        }
                    }
                    Err(e) => {
                        let err = envelope("error", hub.current_seq(), json!({ "message": e }));
                        if !send_text(&mut socket, &err).await {
                            break;
                        }
                    }
                }
            }
            ev = rx.recv() => match ev {
                Ok(ev) => {
                    if !sub.wants(ev.topic)
                        || sent_up_to.get(&ev.topic).is_some_and(|s| ev.seq <= *s)
                    {
                        continue;
                    }
                    if ev.topic == Topic::Meters {
                        // Keep to the client's rate on average: meters come
                        // on the sampler's tick, so allow half a tick early.
                        let now = Instant::now();
                        if next_meter.is_some_and(|due| now + TICK / 2 < due) {
                            continue;
                        }
                        let interval = sub.meter_interval();
                        next_meter = Some(match next_meter {
                            Some(due) if due + interval > now => due + interval,
                            _ => now + interval,
                        });
                    }
                    if !send_text(&mut socket, &ev.json).await {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(missed)) => {
                    let lagged = envelope(
                        "lagged",
                        hub.current_seq(),
                        json!({ "missed": missed }),
                    );
                    if !send_text(&mut socket, &lagged).await {
                        break;
                    }
                    if !send_latest(&hub, &mut socket, &sub.topics, &mut sent_up_to).await {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_round_trip_and_default_leaves_out_meters() {
        for t in Topic::ALL {
            assert_eq!(Topic::parse(t.name()), Some(t));
            assert_eq!(serde_json::to_value(t).unwrap(), json!(t.name()));
        }
        assert!(!Topic::defaults().contains(&Topic::Meters));
        assert_eq!(Topic::defaults().len(), Topic::ALL.len() - 1);
    }

    #[test]
    fn subscription_parses_and_validates() {
        let s = Subscription::new(None, None).unwrap();
        assert_eq!(s.topics, Topic::defaults());
        assert_eq!(s.meter_hz, DEFAULT_METER_HZ);

        let names = vec![
            "meters".into(),
            " transport".into(),
            "meters".into(),
            "".into(),
        ];
        let s = Subscription::new(Some(&names), Some(20)).unwrap();
        assert_eq!(s.topics, vec![Topic::Meters, Topic::Transport]);
        assert_eq!(s.meter_interval(), Duration::from_millis(50));

        assert!(Subscription::new(Some(&["nope".into()]), None).is_err());
        assert!(Subscription::new(None, Some(0)).is_err());
        assert!(Subscription::new(None, Some(21)).is_err());
        let many: Vec<String> = (0..100).map(|_| "transport".to_string()).collect();
        assert!(Subscription::new(Some(&many), None).is_err());
        // An empty list is allowed: hello and replies only.
        assert!(Subscription::new(Some(&[]), None)
            .unwrap()
            .topics
            .is_empty());
    }

    #[test]
    fn client_message_needs_a_known_type() {
        let m: ClientMessage =
            serde_json::from_str(r#"{"type":"subscribe","topics":["transport"]}"#).unwrap();
        let ClientMessage::Subscribe { topics, meter_hz } = m;
        assert_eq!(topics, vec!["transport"]);
        assert_eq!(meter_hz, None);
        assert!(serde_json::from_str::<ClientMessage>(r#"{"type":"other"}"#).is_err());
    }

    #[test]
    fn publish_numbers_events_and_keeps_state_not_meters() {
        let hub = EventHub::new();
        let mut rx = hub.tx.subscribe();
        let a = hub.publish(Topic::Transport, json!({"x": 1}));
        let b = hub.publish(Topic::Meters, json!({}));
        let c = hub.publish(Topic::Transport, json!({"x": 2}));
        assert_eq!((a.seq, b.seq, c.seq), (1, 2, 3));
        assert_eq!(hub.current_seq(), 3);
        assert_eq!(rx.try_recv().unwrap().seq, 1);

        let latest = hub.latest_for(&Topic::ALL);
        assert_eq!(latest.len(), 1, "only the newest transport, no meters");
        assert_eq!(latest[0].seq, 3);
        let v: Value = serde_json::from_str(&latest[0].json).unwrap();
        assert_eq!(v["type"], "transport");
        assert_eq!(v["seq"], 3);
        assert_eq!(v["data"]["x"], 2);
        assert!(v["ts_ms"].as_u64().unwrap() > 0);
    }

    #[test]
    fn nudge_without_sampler_is_a_no_op() {
        let hub = EventHub::new();
        hub.nudge();
        assert!(!hub.sampler_running.load(Ordering::Relaxed));
    }
}
