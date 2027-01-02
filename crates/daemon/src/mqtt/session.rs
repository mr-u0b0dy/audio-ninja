// SPDX-License-Identifier: Apache-2.0

//! One connection to the broker, kept up until it is stopped.
//!
//! Three tasks: one drives the MQTT client and reconnects, one carries out
//! commands in order (loading an input can take a while), and the session
//! itself, which publishes what changed.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::response::Json;
use rumqttc::{
    AsyncClient, ConnectReturnCode, ConnectionError, EventLoop, Incoming, LastWill, MqttOptions,
    Publish, QoS,
};
use tokio::sync::{broadcast, mpsc, oneshot, Notify};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, sleep_until, timeout, Instant};
use tracing::{info, warn};

use audio_ninja::receiver::synced::percent_to_db;

use super::entities::{self, Command, Now, Topics, QUEUE_SOURCE};
use super::{lock, Link, MqttConfig, Password, Status};
use crate::events::{Event, Topic};
use crate::now_playing::now_playing;
use crate::receivers::ReceiverUpdate;
use crate::{api, queue, receivers, AppState};

const KEEP_ALIVE: Duration = Duration::from_secs(30);
/// First and longest wait before trying to connect again.
const RETRY: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));
/// How often the diagnostic sensors are looked at. Home Assistant stores
/// every value it gets.
const MEASURE: Duration = Duration::from_secs(10);
/// Home Assistant asks for a random wait before answering its start.
const MAX_BIRTH_WAIT_MS: u64 = 2000;
/// How long to wait for the broker when leaving.
const GOODBYE: Duration = Duration::from_secs(2);
/// Messages queued for the broker; more than everything there is to say.
const OUTBOX: usize = 256;
/// Largest message taken in and sent. Commands are tiny.
const MAX_IN: usize = 16 * 1024;
const MAX_OUT: usize = 1024 * 1024;
/// Largest cover sent. Some brokers hang up on messages over 1 MiB.
const MAX_COVER: usize = 1_000_000;

/// Where to connect and as whom.
#[derive(Debug)]
pub(super) struct Login {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<Password>,
}

/// How a session ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Goodbye {
    /// Say that the daemon is offline.
    Offline,
    /// Take back the topics: they will have other names.
    Clear,
    /// Take back the topics and the device in Home Assistant.
    Remove,
}

pub(super) struct Session {
    stop: oneshot::Sender<Goodbye>,
    task: JoinHandle<()>,
}

impl Session {
    pub fn start(
        state: AppState,
        login: Login,
        cfg: &MqttConfig,
        identity: &str,
        status: Arc<Mutex<Status>>,
    ) -> Self {
        let (stop, stopped) = oneshot::channel();
        let run = Run {
            state,
            address: format!("{}:{}", login.host, login.port),
            topics: Topics::new(cfg.base_topic()),
            prefix: cfg.discovery_prefix().into(),
            id: format!("audio_ninja_{identity}"),
            status,
            sources: Vec::new(),
            sent: BTreeMap::new(),
            sent_cover: None,
        };
        let task = tokio::spawn(run.run(login, stopped));
        Self { stop, task }
    }

    pub async fn stop(mut self, how: Goodbye) {
        let _ = self.stop.send(how);
        if timeout(GOODBYE * 2, &mut self.task).await.is_err() {
            self.task.abort();
        }
    }
}

/// What the task that drives the client reports.
enum Heard {
    Up,
    Down(String),
    Message(Publish),
}

/// Why there is no connection, for the user.
fn reason(e: &ConnectionError) -> String {
    match e {
        ConnectionError::ConnectionRefused(
            ConnectReturnCode::BadUserNamePassword | ConnectReturnCode::NotAuthorized,
        ) => "the broker refused the user name or password".into(),
        ConnectionError::ConnectionRefused(code) => format!("the broker refused: {code:?}"),
        ConnectionError::Io(e) => e.to_string(),
        ConnectionError::NetworkTimeout | ConnectionError::FlushTimeout => {
            "the broker did not answer".into()
        }
        _ => "the connection broke off".into(),
    }
}

async fn drive(mut client: EventLoop, tx: mpsc::Sender<Heard>) {
    let mut wait = RETRY.0;
    let mut up_since = None;
    loop {
        let heard = match client.poll().await {
            Ok(rumqttc::Event::Incoming(Incoming::ConnAck(_))) => {
                up_since = Some(Instant::now());
                Heard::Up
            }
            Ok(rumqttc::Event::Incoming(Incoming::Publish(p))) => Heard::Message(p),
            Ok(_) => continue,
            Err(e) => {
                // A connection that lasted counts as a success.
                if up_since
                    .take()
                    .is_some_and(|t: Instant| t.elapsed() > RETRY.1)
                {
                    wait = RETRY.0;
                }
                if tx.send(Heard::Down(reason(&e))).await.is_err() {
                    return;
                }
                sleep(wait).await;
                wait = (wait * 2).min(RETRY.1);
                continue;
            }
        };
        if tx.send(heard).await.is_err() {
            return;
        }
    }
}

async fn next_event(rx: &mut Option<broadcast::Receiver<Arc<Event>>>) {
    let Some(rx) = rx else {
        return std::future::pending().await;
    };
    loop {
        match rx.recv().await {
            Ok(ev) => match ev.topic {
                Topic::Transport
                | Topic::Config
                | Topic::Queue
                | Topic::Receivers
                | Topic::NowPlaying => return,
                _ => {}
            },
            Err(broadcast::error::RecvError::Lagged(_)) => return,
            Err(broadcast::error::RecvError::Closed) => return std::future::pending().await,
        }
    }
}

struct Run {
    state: AppState,
    address: String,
    topics: Topics,
    prefix: String,
    id: String,
    status: Arc<Mutex<Status>>,
    /// What Home Assistant can choose from.
    sources: Vec<String>,
    /// The last payload of each state topic.
    sent: BTreeMap<String, String>,
    /// The id of the last cover, empty for none.
    sent_cover: Option<String>,
}

impl Run {
    fn options(&self, login: Login) -> MqttOptions {
        let host = match login.host.contains(':') {
            true => format!("[{}]", login.host),
            false => login.host,
        };
        let mut o = MqttOptions::new(self.id.replace('_', "-"), host, login.port);
        o.set_keep_alive(KEEP_ALIVE)
            .set_max_packet_size(MAX_IN, MAX_OUT)
            .set_last_will(LastWill::new(
                self.topics.availability(),
                "offline",
                QoS::AtLeastOnce,
                true,
            ));
        if let Some(user) = login.username {
            o.set_credentials(user, login.password.map(|p| p.0).unwrap_or_default());
        }
        o
    }

    async fn run(mut self, login: Login, mut stop: oneshot::Receiver<Goodbye>) {
        let (client, eventloop) = AsyncClient::new(self.options(login), OUTBOX);
        let (tx, mut heard) = mpsc::channel(32);
        let (commands, todo) = mpsc::channel(32);
        // Ended with the session, however that ends.
        let mut tasks = JoinSet::new();
        tasks.spawn(drive(eventloop, tx));
        let obeyed = Arc::new(Notify::new());
        tasks.spawn(obey(self.state.clone(), todo, obeyed.clone()));

        // The sampler behind the events runs only while connected.
        let mut events = None;
        let mut up = false;
        let mut announce_at: Option<Instant> = None;
        let mut measure = tokio::time::interval(MEASURE);
        measure.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                how = &mut stop => {
                    if up {
                        self.leave(&client, how.unwrap_or(Goodbye::Offline));
                        let gone = async {
                            while !matches!(heard.recv().await, None | Some(Heard::Down(_))) {}
                        };
                        let _ = timeout(GOODBYE, gone).await;
                    }
                    return;
                }
                h = heard.recv() => match h {
                    None => return,
                    Some(Heard::Up) => {
                        info!("MQTT: connected to {}", self.address);
                        *lock(&self.status) = Status { link: Link::Connected, last_error: None };
                        up = true;
                        events = Some(self.state.events.subscribe(&self.state));
                        self.sent.clear();
                        self.sent_cover = None;
                        self.subscribe(&client);
                        self.announce(&client).await;
                    }
                    Some(Heard::Down(why)) => {
                        let mut status = lock(&self.status);
                        // Once, not at every try.
                        if status.last_error.as_ref() != Some(&why) {
                            warn!("MQTT: not connected to {}: {why}; it keeps trying", self.address);
                        }
                        *status = Status { link: Link::Connecting, last_error: Some(why) };
                        up = false;
                        events = None;
                        announce_at = None;
                    }
                    Some(Heard::Message(m)) => {
                        if m.topic == format!("{}/status", self.prefix) {
                            if m.payload.as_ref() == b"online" && announce_at.is_none() {
                                announce_at = Some(Instant::now() + birth_wait());
                            }
                        } else {
                            self.take(&m, &commands);
                        }
                    }
                },
                _ = next_event(&mut events) => self.publish_states(&client).await,
                // The queue may load the file that played already, which is
                // no event.
                _ = obeyed.notified(), if up => self.publish_states(&client).await,
                _ = measure.tick(), if up => {
                    self.publish_states(&client).await;
                    self.publish_measurements(&client).await;
                }
                _ = sleep_until(announce_at.unwrap_or_else(Instant::now)), if announce_at.is_some() => {
                    announce_at = None;
                    self.announce(&client).await;
                }
            }
        }
    }

    fn subscribe(&self, client: &AsyncClient) {
        let status = format!("{}/status", self.prefix);
        for filter in self.topics.command_filters().into_iter().chain([status]) {
            if client.try_subscribe(filter, QoS::AtLeastOnce).is_err() {
                warn!("MQTT: could not subscribe");
            }
        }
    }

    /// Whether it was handed to the client.
    fn send(
        &self,
        client: &AsyncClient,
        topic: String,
        payload: impl Into<Vec<u8>>,
        retain: bool,
    ) -> bool {
        client
            .try_publish(topic, QoS::AtLeastOnce, retain, payload)
            .is_ok()
    }

    /// Hand a command on, if the message is one.
    fn take(&self, m: &Publish, commands: &mpsc::Sender<Command>) {
        match self.topics.command(&m.topic, &m.payload) {
            None => {}
            // It would be done again at every connection.
            Some(_) if m.retain => {
                warn!("MQTT: ignored a retained command on {:?}", m.topic)
            }
            Some(Err(e)) => warn!("MQTT: {e:?}"),
            Some(Ok(c)) => {
                if commands.try_send(c).is_err() {
                    warn!("MQTT: too many commands at once; one was left out");
                }
            }
        }
    }

    /// Describe the device, then say how it is doing.
    async fn announce(&mut self, client: &AsyncClient) {
        let Json(inputs) = api::list_input_devices(State(self.state.clone())).await;
        self.sources = entities::sources(inputs.into_iter().map(|d| d.name));
        let snap = self.state.engine.read().await.audio().snapshot();
        let receivers = self.state.receivers.view(&snap);
        let d = entities::discovery(&self.topics, &self.id, &self.sources, &receivers);
        let topic = entities::discovery_topic(&self.prefix, &self.id);
        // Not retained: it is sent again whenever Home Assistant starts, which
        // its documentation prefers to messages that outlive the device.
        self.send(client, topic, d.to_string(), false);
        self.publish_states(client).await;
        self.publish_measurements(client).await;
        self.publish(
            client,
            [(self.topics.availability(), "online".into())].into(),
        );
    }

    async fn publish_states(&mut self, client: &AsyncClient) {
        let states = self.now(|now, t| now.states(t)).await;
        self.publish(client, states);
        self.publish_cover(client).await;
    }

    async fn publish_cover(&mut self, client: &AsyncClient) {
        let snap = self.state.engine.read().await.audio().snapshot();
        let cover = now_playing(&self.state, &snap).1;
        let cover = cover.filter(|c| c.data().len() <= MAX_COVER);
        let id = cover.as_ref().map(|c| c.id()).unwrap_or_default();
        if self.sent_cover.as_ref() == Some(&id) {
            return;
        }
        let available = if cover.is_some() { "online" } else { "offline" };
        let data = cover.map(|c| c.data().to_vec()).unwrap_or_default();
        if self.send(client, self.topics.cover(), data, true) {
            self.sent_cover = Some(id);
            let topic = self.topics.cover_availability();
            self.publish(client, [(topic, available.into())].into());
        }
    }

    async fn publish_measurements(&mut self, client: &AsyncClient) {
        let m = self.now(|now, t| now.measurements(t)).await;
        self.publish(client, m);
    }

    async fn now<T>(&self, f: impl FnOnce(&Now<'_>, &Topics) -> T) -> T {
        let snap = self.state.engine.read().await.audio().snapshot();
        let receivers = self.state.receivers.view(&snap);
        let now = Now {
            snap: &snap,
            receivers: &receivers,
            playing: &now_playing(&self.state, &snap).0,
            from_queue: self.state.queue.loaded(snap.load_seq),
            mode: self.state.queue.mode(),
            sources: &self.sources,
        };
        f(&now, &self.topics)
    }

    /// Publish what differs from what was sent last.
    fn publish(&mut self, client: &AsyncClient, states: BTreeMap<String, String>) {
        for (topic, payload) in states {
            if self.sent.get(&topic) != Some(&payload)
                && self.send(client, topic.clone(), payload.clone(), true)
            {
                self.sent.insert(topic, payload);
            }
        }
    }

    fn leave(&self, client: &AsyncClient, how: Goodbye) {
        if how == Goodbye::Remove {
            let topic = entities::discovery_topic(&self.prefix, &self.id);
            self.send(client, topic, String::new(), true);
        }
        if how == Goodbye::Offline {
            self.send(client, self.topics.availability(), "offline", true);
        } else {
            // An empty message takes back the retained one.
            for topic in self.sent.keys().cloned().chain([self.topics.cover()]) {
                self.send(client, topic, String::new(), true);
            }
        }
        let _ = client.try_disconnect();
    }
}

fn birth_wait() -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    Duration::from_millis(u64::from(nanos / 1000) % MAX_BIRTH_WAIT_MS)
}

async fn obey(state: AppState, mut todo: mpsc::Receiver<Command>, done: Arc<Notify>) {
    while let Some(command) = todo.recv().await {
        info!("MQTT: {command:?}");
        if let Err(e) = execute(&state, command).await {
            warn!("MQTT: {e:?}");
        }
        state.events.nudge();
        done.notify_one();
    }
}

/// Do as the API does.
async fn execute(state: &AppState, command: Command) -> Result<(), String> {
    let app = || State(state.clone());
    let play = || async {
        let played = api::transport_play(app()).await;
        played.map(drop).map_err(|(_, Json(e))| e.error)
    };
    let play_queue = || async {
        let current = state.queue.view().current_index.unwrap_or(0);
        queue::play_index(state, current).await.map(drop)
    };
    match command {
        Command::Play => {
            let loaded = state.engine.read().await.audio().snapshot().media.is_some();
            // After a restart the queue is there but nothing is loaded.
            if !loaded && !state.queue.view().items.is_empty() {
                play_queue().await
            } else {
                play().await
            }
        }
        Command::Pause => {
            api::transport_pause(app()).await;
            Ok(())
        }
        Command::Stop => {
            api::transport_stop(app()).await;
            Ok(())
        }
        Command::Volume(percent) => {
            let audio = state.engine.read().await.audio();
            let mut processing = audio.snapshot().processing;
            processing.volume_db = percent_to_db(percent);
            audio.set_processing(processing.clone());
            state
                .remember(move |c| c.processing.volume_db = processing.volume_db)
                .await;
            Ok(())
        }
        Command::Source(name) if name == QUEUE_SOURCE => play_queue().await,
        Command::Source(name) => {
            let request = api::LoadInputRequest {
                device: Some(name),
                sample_rate: None,
            };
            let loaded = api::load_live_input(app(), Some(Json(request))).await;
            loaded.map_err(|(_, Json(e))| e.error).map(drop)?;
            play().await
        }
        Command::Shuffle(on) => {
            queue::set_mode(state, Some(on), None).await;
            Ok(())
        }
        Command::Repeat(repeat) => {
            queue::set_mode(state, None, Some(repeat)).await;
            Ok(())
        }
        Command::Receiver(id, on) => {
            let request = ReceiverUpdate {
                enabled: Some(on),
                name: None,
                port: None,
                server: None,
            };
            receivers::update(app(), Path(id), Json(request))
                .await
                .map(drop)
                .map_err(|(_, Json(e))| e["error"].as_str().unwrap_or("failed").into())
        }
    }
}
