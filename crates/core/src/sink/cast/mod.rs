// SPDX-License-Identifier: Apache-2.0

//! Google Cast speakers, displays and speaker groups as stereo zones.
//!
//! Devices announce themselves over mDNS (`_googlecast._tcp`); a speaker
//! group is announced like a device of its own. Each is a sink `cast:<id>`:
//! opening it registers an HTTP stream for it in the [`StreamHub`] (A5), then
//! launches Google's Default Media Receiver on the device and has it load
//! that stream; closing it stops the app.
//!
//! Someone may cast something else to a device in use, or stop it from their
//! phone. Audio Ninja then leaves the device alone ([`PlayState::TakenOver`])
//! until it is asked to play there again ([`CastServer::resume`]).
//!
//! Devices buffer what they fetch for seconds. That buffering is the device's
//! `buffer_ms` (default [`DEFAULT_BUFFER_MS`], a guess), which the user can
//! tune: up to 200 ms of it is made up by sending audio early, and the rest
//! is reported as the sink's latency (see [`super::http_stream`]).
//!
//! Written from Google's public Cast documentation (media messages, the
//! Default Media Receiver, supported media) and the published
//! `cast_channel.proto` of Chromium and Open Screen; no code is taken from
//! either. TLS is rustls.
//!
//! Network work never happens on the engine thread: a controller thread per
//! device in use holds the connection, answers its heartbeat, and connects
//! again with backoff when it drops.

pub mod channel;
pub mod proto;
pub mod session;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing::{debug, info, warn};

use self::channel::Channel;
use self::session::{Event, Failure, Session};
use super::http_stream::{self, HttpStreamSink, Stream, StreamFormat, StreamHub};
use super::{SinkCapabilities, SinkError, SinkInfo, SinkKind, SinkShared, SpeakerSink};

/// The prefix of Cast sink ids: `cast:<id>`.
pub const PREFIX: &str = "cast:";
/// What devices announce themselves as.
pub const SERVICE: &str = "_googlecast._tcp.local.";
/// Buffering assumed for a device until the user tunes it.
pub const DEFAULT_BUFFER_MS: u32 = 3000;
/// Sample rates Cast devices play.
pub const SAMPLE_RATES: [u32; 5] = [32_000, 44_100, 48_000, 88_200, 96_000];
/// The formats Cast devices play of those a stream comes in. WAV is what
/// they get unless the user chooses: it has no blocks to wait for, and
/// players that buffer a number of bytes hold less of it.
pub const FORMATS: [StreamFormat; 2] = [StreamFormat::Wav, StreamFormat::Flac];
/// How long to listen for devices when asked to search.
const SEARCH_WAIT: Duration = Duration::from_millis(2500);
/// A closed sink stops the app only after this long, so the engine
/// reopening its outputs does not interrupt the device.
const STOP_GRACE: Duration = Duration::from_secs(3);
/// A device that has not fetched the stream for this long is told to load
/// it again.
const RECONNECT_AFTER: Duration = Duration::from_secs(10);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// How long the controller listens to the device before it looks at what is
/// asked of it.
const POLL: Duration = Duration::from_millis(100);
/// What the device is told the stream is called.
const TITLE: &str = "Audio Ninja";

/// Said when a device cannot reach the stream.
pub const UNREACHABLE: &str = "the daemon listens on this computer only, so the device cannot \
fetch the stream; start it with --bind 0.0.0.0 (or set bind in [api]) to let devices on the network reach it";
/// Said when something else plays on a device in use.
pub const TAKEN_OVER: &str =
    "something else plays on it, or it was stopped from another app; start it again to take it back";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `id` may follow `cast:` in a sink id: 1–64 of `A-Z a-z 0-9 - _`.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// A device as it announces itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub model: String,
    pub address: SocketAddr,
    /// A speaker group (or stereo pair), answered for by one of its speakers.
    pub group: bool,
}

/// Bits of the `ca` (capabilities) entry.
const CA_AUDIO_OUT: u32 = 1 << 2;
const CA_GROUP: u32 = 1 << 5;
const GROUP_MODEL: &str = "Google Cast Group";

impl Found {
    /// Read an announcement: its TXT entries, addresses and port. `None` for
    /// one that cannot be used, such as a device without sound.
    pub fn from_announcement(
        txt: impl Fn(&str) -> Option<String>,
        addresses: impl IntoIterator<Item = IpAddr>,
        port: u16,
    ) -> Option<Self> {
        let id = txt("id").filter(|id| valid_id(id))?;
        let capabilities = txt("ca").and_then(|ca| ca.parse::<u32>().ok());
        if capabilities.is_some_and(|ca| ca & CA_AUDIO_OUT == 0) {
            return None;
        }
        let ip = addresses
            .into_iter()
            .filter(|ip| usable(*ip))
            .min_by_key(|ip| (!ip.is_ipv4(), *ip))?;
        let short = |s: String| s.chars().take(80).collect::<String>();
        let model = short(txt("md").unwrap_or_default());
        Some(Self {
            name: txt("fn")
                .map(|n| short(n.trim().to_string()))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| id.clone()),
            group: model == GROUP_MODEL || capabilities.is_some_and(|ca| ca & CA_GROUP != 0),
            model,
            address: SocketAddr::new(ip, port),
            id,
        })
    }

    fn from_mdns(info: &mdns_sd::ResolvedService) -> Option<Self> {
        Self::from_announcement(
            |key| info.get_property_val_str(key).map(str::to_string),
            info.get_addresses()
                .iter()
                .map(mdns_sd::ScopedIp::to_ip_addr),
            info.get_port(),
        )
    }
}

/// An address another device can have. Link-local IPv6 needs to know the
/// interface, which the announcement does not say.
fn usable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_loopback() && !v4.is_unspecified() && !v4.is_multicast(),
        IpAddr::V6(v6) => {
            !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
                && !v6.is_unicast_link_local()
        }
    }
}

/// What the user can set per device (saved in the setup).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceSettings {
    /// How much the device buffers; the rest of it beyond 200 ms is the
    /// sink's latency.
    pub buffer_ms: u32,
    /// The stream format, one of [`FORMATS`]; `None` is WAV.
    pub format: Option<StreamFormat>,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            buffer_ms: DEFAULT_BUFFER_MS,
            format: None,
        }
    }
}

impl DeviceSettings {
    pub fn check(&self) -> Result<(), String> {
        if self.buffer_ms > http_stream::MAX_BUFFER_MS {
            return Err(format!(
                "buffer_ms is at most {}",
                http_stream::MAX_BUFFER_MS
            ));
        }
        match self.format {
            Some(f) if !FORMATS.contains(&f) => Err(format!(
                "Cast devices do not play {}; use wav or flac",
                f.ext()
            )),
            _ => Ok(()),
        }
    }
}

/// A device as remembered between runs, so that saved zones work before it
/// is found again.
#[derive(Clone, Debug, PartialEq)]
pub struct RememberedDevice {
    pub id: String,
    pub name: String,
    pub address: SocketAddr,
    pub group: bool,
    pub settings: DeviceSettings,
}

/// What the controller is doing with a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayState {
    Idle,
    Starting,
    Playing,
    /// Paused from another app.
    Paused,
    /// Something else plays on it, or it was stopped from another app.
    TakenOver,
    Error,
}

/// A device's state, for the API.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeviceStatus {
    /// The sink id, `cast:<id>`.
    pub id: String,
    pub device_id: String,
    pub name: String,
    pub model: String,
    /// A speaker group or stereo pair.
    pub group: bool,
    pub address: SocketAddr,
    /// Announced on the network now.
    pub online: bool,
    pub buffer_ms: u32,
    /// The part of `buffer_ms` not made up by sending early: how long after
    /// the timeline the device is heard.
    pub latency_ms: u32,
    /// The chosen format, or `None` for automatic.
    pub format: Option<StreamFormat>,
    /// The format it was last told to play.
    pub playing_format: Option<StreamFormat>,
    pub state: PlayState,
    pub last_error: Option<String>,
    /// A sink is open (the device is in a zone and audio runs).
    pub in_use: bool,
    /// Connections to its stream now.
    pub clients: usize,
}

struct EntryState {
    name: String,
    model: String,
    group: bool,
    address: SocketAddr,
    online: bool,
    settings: DeviceSettings,
    opens: usize,
    closed_at: Instant,
    controller: bool,
    /// Load the stream again: it changed.
    reload: bool,
    /// Play even if the device is busy: the user just asked for it.
    claim: bool,
    rate: u32,
    play: PlayState,
    playing_format: Option<StreamFormat>,
    last_error: Option<String>,
}

struct Entry {
    id: String,
    state: Mutex<EntryState>,
    wake: Condvar,
}

impl Entry {
    fn new(d: &RememberedDevice, model: String, online: bool) -> Arc<Self> {
        Arc::new(Self {
            id: d.id.clone(),
            state: Mutex::new(EntryState {
                name: d.name.clone(),
                model,
                group: d.group,
                address: d.address,
                online,
                settings: d.settings.clone(),
                opens: 0,
                closed_at: Instant::now(),
                controller: false,
                reload: false,
                claim: false,
                rate: 0,
                play: PlayState::Idle,
                playing_format: None,
                last_error: None,
            }),
            wake: Condvar::new(),
        })
    }

    fn sink_id(&self) -> String {
        format!("{PREFIX}{}", self.id)
    }

    fn wait<'a>(
        &self,
        st: MutexGuard<'a, EntryState>,
        time: Duration,
    ) -> MutexGuard<'a, EntryState> {
        self.wake
            .wait_timeout(st, time)
            .map(|(g, _)| g)
            .unwrap_or_else(|p| p.into_inner().0)
    }
}

fn latency_ms(buffer_ms: u32) -> u32 {
    buffer_ms.saturating_sub((http_stream::MAX_LEAD_NS / 1_000_000) as u32)
}

/// The Cast devices this process knows, found and remembered.
pub struct CastServer {
    hub: Arc<StreamHub>,
    entries: Mutex<HashMap<String, Arc<Entry>>>,
    /// Devices on the network can reach the daemon's HTTP port.
    reachable: AtomicBool,
    discovering: AtomicBool,
    stop_grace_ms: AtomicU64,
    reconnect_after_ms: AtomicU64,
}

impl CastServer {
    pub fn new(hub: Arc<StreamHub>) -> Arc<Self> {
        Arc::new(Self {
            hub,
            entries: Mutex::new(HashMap::new()),
            reachable: AtomicBool::new(false),
            discovering: AtomicBool::new(false),
            stop_grace_ms: AtomicU64::new(STOP_GRACE.as_millis() as u64),
            reconnect_after_ms: AtomicU64::new(RECONNECT_AFTER.as_millis() as u64),
        })
    }

    /// Change how long a closed sink waits before the device is stopped, and
    /// how long a device may go without fetching the stream before it is told
    /// to load it again (shorter in tests).
    pub fn set_timing(&self, stop_grace: Duration, reconnect_after: Duration) {
        self.stop_grace_ms
            .store(stop_grace.as_millis() as u64, Ordering::Release);
        self.reconnect_after_ms
            .store(reconnect_after.as_millis() as u64, Ordering::Release);
    }

    fn stop_grace(&self) -> Duration {
        Duration::from_millis(self.stop_grace_ms.load(Ordering::Acquire))
    }

    fn reconnect_after(&self) -> Duration {
        Duration::from_millis(self.reconnect_after_ms.load(Ordering::Acquire))
    }

    /// Whether devices on the network can reach the daemon's HTTP port (the
    /// API listens beyond loopback).
    pub fn set_network_reachable(&self, reachable: bool) {
        self.reachable.store(reachable, Ordering::Release);
    }

    pub fn network_reachable(&self) -> bool {
        self.reachable.load(Ordering::Acquire)
    }

    fn entry(&self, id: &str) -> Option<Arc<Entry>> {
        lock(&self.entries).get(id).cloned()
    }

    fn entries(&self) -> Vec<Arc<Entry>> {
        let mut v: Vec<_> = lock(&self.entries).values().cloned().collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    /// Every known device as a sink.
    pub fn devices(&self) -> Vec<SinkInfo> {
        self.entries().iter().map(|e| Self::info(e)).collect()
    }

    fn info(e: &Entry) -> SinkInfo {
        let st = lock(&e.state);
        let mut name = format!("{} (Google Cast, stereo zone", st.name);
        if !st.online {
            name.push_str(", not seen");
        }
        name.push(')');
        SinkInfo {
            id: e.sink_id(),
            name,
            kind: SinkKind::Cast,
            channels: http_stream::CHANNELS,
            capabilities: SinkCapabilities {
                discrete_channels: false,
                max_channels: http_stream::CHANNELS,
                sample_rates: SAMPLE_RATES.to_vec(),
                stereo_zone: true,
            },
            // Devices run on their own clocks.
            clock_domain: e.sink_id(),
            is_default: false,
            codec: None,
            local: None,
        }
    }

    fn known(&self, id: &str) -> Result<Arc<Entry>, SinkError> {
        self.entry(id)
            .ok_or_else(|| SinkError::NotFound(format!("{PREFIX}{id} (no such Cast device found)")))
    }

    pub fn probe(&self, id: &str) -> Result<SinkInfo, SinkError> {
        Ok(Self::info(&*self.known(id)?))
    }

    /// The device's state.
    pub fn status(&self, id: &str) -> Option<DeviceStatus> {
        let e = self.entry(id)?;
        let clients = self.hub.get(&e.sink_id()).map_or(0, |s| s.clients());
        let st = lock(&e.state);
        Some(DeviceStatus {
            id: e.sink_id(),
            device_id: e.id.clone(),
            name: st.name.clone(),
            model: st.model.clone(),
            group: st.group,
            address: st.address,
            online: st.online,
            buffer_ms: st.settings.buffer_ms,
            latency_ms: latency_ms(st.settings.buffer_ms),
            format: st.settings.format,
            playing_format: st.playing_format,
            state: st.play,
            last_error: st.last_error.clone(),
            in_use: st.opens > 0,
            clients,
        })
    }

    pub fn statuses(&self) -> Vec<DeviceStatus> {
        self.entries()
            .iter()
            .filter_map(|e| self.status(&e.id))
            .collect()
    }

    /// Change a device's settings. A changed format loads the stream again; a
    /// changed buffer applies when its sink next opens.
    pub fn set_settings(&self, id: &str, settings: DeviceSettings) -> Result<(), String> {
        settings.check()?;
        let e = self
            .entry(id)
            .ok_or_else(|| format!("no Cast device {id}"))?;
        if let Some(s) = self.hub.get(&e.sink_id()) {
            s.set_buffer_ms(settings.buffer_ms);
        }
        let mut st = lock(&e.state);
        st.reload |= st.settings.format != settings.format;
        st.settings = settings;
        drop(st);
        e.wake.notify_all();
        Ok(())
    }

    /// Play on a device in use again, in place of whatever runs on it now.
    pub fn resume(&self, id: &str) -> Result<(), String> {
        let e = self
            .entry(id)
            .ok_or_else(|| format!("no Cast device {id}"))?;
        let mut st = lock(&e.state);
        if st.opens == 0 {
            return Err(format!(
                "{} is not in use: put it in a stereo zone and play something",
                st.name
            ));
        }
        st.claim = true;
        st.reload = true;
        drop(st);
        e.wake.notify_all();
        Ok(())
    }

    /// Like [`CastServer::resume`], but only if something else took the device:
    /// for one that was just put in a zone (again).
    pub fn retake(&self, id: &str) {
        let taken = self
            .entry(id)
            .is_some_and(|e| lock(&e.state).play == PlayState::TakenOver);
        if taken {
            let _ = self.resume(id);
        }
    }

    /// What to save for a device.
    pub fn remembered(&self, id: &str) -> Option<RememberedDevice> {
        let e = self.entry(id)?;
        let st = lock(&e.state);
        Some(RememberedDevice {
            id: e.id.clone(),
            name: st.name.clone(),
            address: st.address,
            group: st.group,
            settings: st.settings.clone(),
        })
    }

    /// Know a device from the setup before it is found.
    pub fn remember(&self, d: &RememberedDevice) -> Result<(), String> {
        if !valid_id(&d.id) {
            return Err(format!("bad Cast device id {:?}", d.id));
        }
        d.settings.check()?;
        let mut entries = lock(&self.entries);
        match entries.get(&d.id) {
            Some(e) => lock(&e.state).settings = d.settings.clone(),
            None => {
                entries.insert(d.id.clone(), Entry::new(d, String::new(), false));
            }
        }
        Ok(())
    }

    /// Take note of a device that announced itself. One that moved (a group
    /// that another speaker now answers for) is followed.
    pub fn found(&self, f: Found) {
        let mut entries = lock(&self.entries);
        let Some(e) = entries.get(&f.id) else {
            info!("Cast device found: {} ({}, {})", f.name, f.model, f.id);
            let d = RememberedDevice {
                id: f.id.clone(),
                name: f.name,
                address: f.address,
                group: f.group,
                settings: DeviceSettings::default(),
            };
            entries.insert(f.id, Entry::new(&d, f.model, true));
            return;
        };
        let mut st = lock(&e.state);
        st.name = f.name;
        st.model = f.model;
        st.group = f.group;
        st.address = f.address;
        st.online = true;
    }

    /// A device's announcement ran out or was withdrawn.
    pub fn lost(&self, id: &str) {
        if let Some(e) = self.entry(id) {
            lock(&e.state).online = false;
        }
    }

    /// Open the device's sink: register its stream, open the stream's sink,
    /// and have the controller start the device.
    pub fn open(self: &Arc<Self>, id: &str, sample_rate: u32) -> Result<CastSink, SinkError> {
        let e = self.known(id)?;
        let info = Self::info(&e);
        let fail = |reason: String| SinkError::Open {
            id: e.sink_id(),
            reason,
        };
        if !SAMPLE_RATES.contains(&sample_rate) {
            return Err(fail(format!(
                "Cast devices do not play at {sample_rate} Hz"
            )));
        }
        let buffer_ms = lock(&e.state).settings.buffer_ms;
        let stream = self.hub.register(&e.sink_id(), buffer_ms);
        let inner = stream.open(sample_rate)?;
        let spawn = {
            let mut st = lock(&e.state);
            st.opens += 1;
            if st.rate != sample_rate {
                st.rate = sample_rate;
                st.reload = true;
            }
            !std::mem::replace(&mut st.controller, true)
        };
        if spawn {
            lock(&e.state).claim = true;
            let (server, entry) = (self.clone(), e.clone());
            let spawned = std::thread::Builder::new()
                .name("audio-ninja-cast".into())
                .spawn(move || server.control(&entry, &stream));
            if let Err(err) = spawned {
                let mut st = lock(&e.state);
                st.controller = false;
                st.opens -= 1;
                drop(st);
                return Err(fail(err.to_string()));
            }
        }
        e.wake.notify_all();
        Ok(CastSink {
            inner,
            info,
            entry: e,
        })
    }

    /// Have the device play its stream, connecting to it first unless
    /// `session` is open.
    fn start(
        &self,
        e: &Entry,
        stream: &Arc<Stream>,
        session: &mut Option<Session>,
        ours: Option<&str>,
    ) -> Result<StreamFormat, Failure> {
        let (address, group, claim, format, rate) = {
            let st = lock(&e.state);
            (
                st.address,
                st.group,
                st.claim,
                st.settings.format.unwrap_or(FORMATS[0]),
                st.rate,
            )
        };
        if !address.ip().is_loopback() && !self.network_reachable() {
            return Err(Failure::Failed(UNREACHABLE.into()));
        }
        let token = if group {
            // Which speakers of a group fetch the stream is not documented,
            // so its token is not bound to the one that answers for it.
            stream.share_token().to_string()
        } else {
            stream.issue_token(address.ip())
        };
        let path = http_stream::stream_path(&e.sink_id(), format, &token);
        let url = self
            .hub
            .url_toward(address.ip(), &path)
            .map_err(|err| Failure::Failed(format!("no route to the device: {err}")))?;
        let session = match session {
            Some(s) => s,
            None => session.insert(Session::open(address, claim, ours)?),
        };
        session.load(
            &url,
            &format.content_type(rate, http_stream::CHANNELS),
            TITLE,
        )?;
        Ok(format)
    }

    /// The controller of one device in use. Runs until its sink has been
    /// closed for the stop grace (3 s unless changed), then stops the app.
    fn control(&self, e: &Arc<Entry>, stream: &Arc<Stream>) {
        let mut session: Option<Session> = None;
        // The last session the device had for us, to know it again.
        let mut ours: Option<String> = None;
        // When the stream was loaded, and when it was last being fetched.
        let mut loaded: Option<Instant> = None;
        let mut fetched = Instant::now();
        let mut backoff = Duration::from_secs(1);
        let mut next_try = Instant::now();
        let (grace, reconnect) = (self.stop_grace(), self.reconnect_after());
        loop {
            let mut st = lock(&e.state);
            let now = Instant::now();
            if st.opens == 0 && now.duration_since(st.closed_at) >= grace {
                drop(st);
                if let Some(s) = session.take() {
                    if let Err(err) = s.stop() {
                        debug!("Cast {}: stopping it failed: {err}", e.id);
                    }
                }
                stream.revoke_tokens();
                let mut st = lock(&e.state);
                st.play = PlayState::Idle;
                st.playing_format = None;
                st.last_error = None;
                if st.opens == 0 {
                    st.controller = false;
                    return;
                }
                // Opened again while the device was being stopped.
                st.claim = true;
                loaded = None;
                next_try = Instant::now();
                continue;
            }

            if stream.clients() > 0 || st.play == PlayState::Paused {
                fetched = now;
            }
            if st.opens > 0 && (st.play != PlayState::TakenOver || st.claim) {
                let dropped = loaded.is_some() && now.duration_since(fetched) >= reconnect;
                if dropped {
                    info!(
                        "Cast {}: the device is not fetching the stream; loading it again",
                        e.id
                    );
                }
                // The user's own ask does not wait for the backoff.
                if (loaded.is_none() || dropped || st.reload) && (now >= next_try || st.claim) {
                    st.reload = false;
                    st.play = PlayState::Starting;
                    drop(st);
                    let result = self.start(e, stream, &mut session, ours.as_deref());
                    ours = session.as_ref().map(|s| s.id().to_string()).or(ours);
                    st = lock(&e.state);
                    st.claim = false;
                    fetched = Instant::now();
                    match result {
                        Ok(format) => {
                            loaded = Some(Instant::now());
                            st.play = PlayState::Playing;
                            st.playing_format = Some(format);
                            st.last_error = None;
                        }
                        Err(failure) => {
                            // The connection may be what is wrong.
                            session = None;
                            loaded = None;
                            next_try = Instant::now() + backoff;
                            backoff = (backoff * 2).min(MAX_BACKOFF);
                            note(e, &mut st, failure);
                        }
                    }
                    continue;
                }
            }

            let Some(s) = &mut session else {
                let wait = next_try
                    .saturating_duration_since(now)
                    .clamp(Duration::from_millis(50), Duration::from_secs(1));
                drop(e.wait(st, wait));
                continue;
            };
            drop(st);
            let event = s.poll(POLL);
            let mut st = lock(&e.state);
            match event {
                Ok(None) => {}
                Ok(Some(Event::Playing)) => {
                    if st.play == PlayState::Paused {
                        st.play = PlayState::Playing;
                    }
                }
                Ok(Some(Event::Paused)) => st.play = PlayState::Paused,
                Ok(Some(Event::Ended(why))) => {
                    loaded = None;
                    next_try = Instant::now() + backoff;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    note(e, &mut st, Failure::Failed(why));
                }
                Ok(Some(Event::TakenOver)) => {
                    session = None;
                    loaded = None;
                    note(e, &mut st, Failure::TakenOver);
                }
                Err(why) => {
                    session = None;
                    loaded = None;
                    next_try = Instant::now() + backoff;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    note(e, &mut st, Failure::Failed(why));
                }
            }
            if loaded.is_some_and(|at| at.elapsed() >= reconnect) {
                backoff = Duration::from_secs(1); // it has been playing well
            }
        }
    }

    fn address(&self, id: &str) -> Result<SocketAddr, String> {
        let e = self
            .entry(id)
            .ok_or_else(|| format!("no Cast device {id}"))?;
        let address = lock(&e.state).address;
        Ok(address)
    }

    /// The device's own volume, 0–100. Blocks on the network.
    pub fn volume(&self, id: &str) -> Result<u8, String> {
        let status = Channel::connect(self.address(id)?)?.receiver_status()?;
        status["volume"]["level"]
            .as_f64()
            .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
            .ok_or_else(|| "the device does not say its volume".into())
    }

    /// Set the device's own volume, 0–100. Blocks on the network.
    pub fn set_volume(&self, id: &str, volume: u8) -> Result<(), String> {
        if volume > 100 {
            return Err("volume is 0-100".into());
        }
        let mut ch = Channel::connect(self.address(id)?)?;
        if ch.receiver_status()?["volume"]["controlType"] == "fixed" {
            return Err("the device has a fixed volume; set it on what it is plugged into".into());
        }
        ch.ask(json!({ "type": "SET_VOLUME", "volume": { "level": f64::from(volume) / 100.0 } }))
            .map(|_| ())
    }

    /// Listen for devices for a few seconds, whether or not discovery runs.
    /// Returns how many announced themselves.
    pub fn search(&self) -> Result<usize, String> {
        let daemon = mdns_sd::ServiceDaemon::new().map_err(|e| e.to_string())?;
        let events = daemon.browse(SERVICE).map_err(|e| e.to_string())?;
        let deadline = Instant::now() + SEARCH_WAIT;
        let mut ids = std::collections::HashSet::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match events.recv_timeout(left) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                    if let Some(f) = Found::from_mdns(&info) {
                        ids.insert(f.id.clone());
                        self.found(f);
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = daemon.shutdown();
        Ok(ids.len())
    }

    /// Follow the devices' announcements, on a thread of its own.
    pub fn start_discovery(self: &Arc<Self>) -> Result<(), String> {
        if self.discovering.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let start = || -> Result<(), String> {
            let daemon = mdns_sd::ServiceDaemon::new().map_err(|e| e.to_string())?;
            let events = daemon.browse(SERVICE).map_err(|e| e.to_string())?;
            let server = self.clone();
            std::thread::Builder::new()
                .name("audio-ninja-cast-mdns".into())
                .spawn(move || {
                    let _daemon = daemon; // it stops when dropped
                    let mut names: HashMap<String, String> = HashMap::new();
                    while let Ok(event) = events.recv() {
                        match event {
                            mdns_sd::ServiceEvent::ServiceResolved(info) => {
                                if let Some(f) = Found::from_mdns(&info) {
                                    names.insert(info.get_fullname().to_string(), f.id.clone());
                                    server.found(f);
                                }
                            }
                            mdns_sd::ServiceEvent::ServiceRemoved(_, full) => {
                                if let Some(id) = names.remove(&full) {
                                    server.lost(&id);
                                }
                            }
                            _ => {}
                        }
                    }
                    server.discovering.store(false, Ordering::Release);
                })
                .map_err(|e| e.to_string())?;
            Ok(())
        };
        start().inspect_err(|_| self.discovering.store(false, Ordering::Release))
    }

    pub fn discovering(&self) -> bool {
        self.discovering.load(Ordering::Acquire)
    }
}

/// Record why a device is not playing.
fn note(e: &Entry, st: &mut EntryState, failure: Failure) {
    let (play, why) = match failure {
        Failure::TakenOver => (PlayState::TakenOver, TAKEN_OVER.to_string()),
        Failure::Failed(why) => (PlayState::Error, why),
    };
    if st.last_error.as_deref() != Some(why.as_str()) {
        warn!("Cast {}: {why}", e.id);
    }
    st.play = play;
    st.playing_format = None;
    st.last_error = Some(why);
}

/// A device's sink: the HTTP stream sink it plays, under its own id.
pub struct CastSink {
    inner: HttpStreamSink,
    info: SinkInfo,
    entry: Arc<Entry>,
}

impl SpeakerSink for CastSink {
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
        self.inner.write_interleaved(samples)
    }
    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        self.inner.write_timed(pts_ns, samples)
    }
    fn lead_ns(&self) -> i64 {
        self.inner.lead_ns()
    }
}

impl Drop for CastSink {
    fn drop(&mut self) {
        let mut st = lock(&self.entry.state);
        st.opens = st.opens.saturating_sub(1);
        st.closed_at = Instant::now();
        drop(st);
        self.entry.wake.notify_all();
    }
}

static SERVER: OnceLock<Arc<CastServer>> = OnceLock::new();

/// Make `server` the one `cast:` sink ids refer to. Only the first call takes
/// effect.
pub fn install(server: Arc<CastServer>) -> Result<(), Arc<CastServer>> {
    SERVER.set(server)
}

pub fn installed() -> Option<&'static Arc<CastServer>> {
    SERVER.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announced(txt: &[(&str, &str)], addresses: &[&str]) -> Option<Found> {
        Found::from_announcement(
            |key| {
                txt.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.to_string())
            },
            addresses.iter().map(|a| a.parse().unwrap()),
            8009,
        )
    }

    #[test]
    fn test_ids() {
        assert!(valid_id("5f9ec1b3ed5979bb4530745bdbe1f4a0"));
        assert!(valid_id("5f9ec1b3-ed59-79bb-4530-745bdbe1f4a0"));
        assert!(!valid_id(""));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("a:b"));
        assert!(!valid_id(&"a".repeat(65)));
    }

    #[test]
    fn test_announcements() {
        let f = announced(
            &[
                ("id", "abc"),
                ("fn", "Küche"),
                ("md", "Nest Mini"),
                ("ca", "199172"),
            ],
            &["fe80::1", "2001:db8::5", "192.168.1.20"],
        )
        .unwrap();
        assert_eq!(f.name, "Küche");
        assert_eq!(f.model, "Nest Mini");
        assert_eq!(f.address, "192.168.1.20:8009".parse().unwrap());
        assert!(!f.group);

        let group = announced(
            &[("id", "g"), ("md", "Google Cast Group"), ("ca", "199204")],
            &["192.168.1.20"],
        )
        .unwrap();
        assert!(group.group);
        assert_eq!(group.name, "g", "no name: its id");

        // No id, no usable address, or no sound: not a speaker to offer.
        let one = ["192.168.1.20"];
        assert_eq!(announced(&[("fn", "x")], &one), None);
        assert_eq!(announced(&[("id", "a/b")], &one), None);
        assert_eq!(announced(&[("id", "a")], &["127.0.0.1", "fe80::1"]), None);
        assert_eq!(announced(&[("id", "a"), ("ca", "8")], &one), None);
        // Capabilities that are missing or unreadable say nothing.
        assert!(announced(&[("id", "a"), ("ca", "?")], &one).is_some());
    }

    #[test]
    fn test_reads_an_mdns_announcement() {
        let txt = [("id", "abc"), ("fn", "Den"), ("md", "Chromecast Audio")];
        let info = mdns_sd::ServiceInfo::new(
            SERVICE,
            "Chromecast-Audio-abc",
            "abc.local.",
            "192.168.1.30",
            8009,
            &txt[..],
        )
        .unwrap();
        let f = Found::from_mdns(&info.as_resolved_service()).unwrap();
        assert_eq!((f.id.as_str(), f.name.as_str()), ("abc", "Den"));
        assert_eq!(f.address, "192.168.1.30:8009".parse().unwrap());
    }

    #[test]
    fn test_settings() {
        let s = |buffer_ms, format| DeviceSettings { buffer_ms, format };
        assert!(DeviceSettings::default().check().is_ok());
        assert!(s(0, Some(StreamFormat::Flac)).check().is_ok());
        assert!(s(30_001, None).check().is_err());
        let err = s(1000, Some(StreamFormat::L16)).check().unwrap_err();
        assert!(err.contains("wav or flac"), "{err}");
        assert_eq!(latency_ms(3000), 2800);
        assert_eq!(latency_ms(100), 0);
    }
}
