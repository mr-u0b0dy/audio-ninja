// SPDX-License-Identifier: Apache-2.0

//! DLNA / UPnP AV renderers (Sonos included) as stereo zones.
//!
//! Renderers are found by SSDP search ([`ssdp`]) and described by their
//! device description. Each is a sink `dlna:<udn>`: opening it registers an
//! HTTP stream for it in the [`StreamHub`]
//! (A5), then points the renderer at that stream with AVTransport
//! `SetAVTransportURI` and `Play`; closing it sends `Stop`. Volume goes
//! through RenderingControl. The stream URL carries a token bound to the
//! renderer's address.
//!
//! Renderers buffer what they fetch, often for seconds. That buffering is
//! the renderer's `buffer_ms` (default [`DEFAULT_BUFFER_MS`]), which the
//! user can tune: up to 200 ms of it is made up by sending audio early, and
//! the rest is reported as the sink's latency (see [`super::http_stream`]).
//!
//! Protocols come from the public UPnP AV specifications (UPnP Device
//! Architecture 1.1, AVTransport:1, RenderingControl:1, ConnectionManager:1)
//! and DLNA's DIDL-Lite metadata.
//!
//! Network work never happens on the engine thread: a controller thread per
//! renderer in use makes the SOAP calls, retries with backoff, and starts
//! the renderer again when it drops the stream (it reconnects).

pub mod http;
pub mod ssdp;
pub mod xml;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use self::http::{HttpError, Url};
use self::xml::Element;
use super::http_stream::{self, HttpStreamSink, Stream, StreamFormat, StreamHub};
use super::{SinkCapabilities, SinkError, SinkInfo, SinkKind, SinkShared, SpeakerSink};

/// The prefix of DLNA sink ids: `dlna:<udn>`.
pub const PREFIX: &str = "dlna:";
/// Buffering assumed for a renderer until the user tunes it. Most
/// renderers buffer one to a few seconds of a network stream.
pub const DEFAULT_BUFFER_MS: u32 = 2000;
/// How often to search for renderers.
pub const SEARCH_INTERVAL: Duration = Duration::from_secs(60);
/// How long to wait for answers to a search.
const SEARCH_WAIT: Duration = Duration::from_millis(2500);
/// A closed sink sends `Stop` only after this long, so the engine
/// reopening its outputs does not interrupt the renderer.
const STOP_GRACE: Duration = Duration::from_secs(3);
/// A renderer that has not fetched the stream this long after `Play`
/// (or dropped it) is started again.
const RECONNECT_AFTER: Duration = Duration::from_secs(10);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// What the renderer is told the stream is called.
const TITLE: &str = "Audio Ninja";

const AV_TRANSPORT: &str = ":service:AVTransport:";
const RENDERING_CONTROL: &str = ":service:RenderingControl:";
const CONNECTION_MANAGER: &str = ":service:ConnectionManager:";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `udn` may follow `dlna:` in a sink id: 1–128 of
/// `A-Z a-z 0-9 - _ . :`.
pub fn valid_udn(udn: &str) -> bool {
    (1..=128).contains(&udn.len())
        && udn
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

/// A service on a renderer: its type (with version) and control URL.
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub service_type: String,
    pub control: Url,
}

/// What a renderer's device description says.
#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    /// The renderer device's UDN, without `uuid:`.
    pub udn: String,
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub av_transport: Service,
    pub rendering_control: Option<Service>,
    pub connection_manager: Option<Service>,
}

/// Every `<device>` in a description, depth first.
fn devices(root: &Element) -> Vec<&Element> {
    fn walk<'a>(dev: &'a Element, out: &mut Vec<&'a Element>) {
        out.push(dev);
        if let Some(list) = dev.child("deviceList") {
            for d in list.elements().filter(|e| e.name == "device") {
                walk(d, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(d) = root.child("device") {
        walk(d, &mut out);
    }
    out
}

fn service(dev: &Element, base: &Url, kind: &str) -> Option<Service> {
    dev.child("serviceList")?
        .elements()
        .filter(|s| s.name == "service")
        .find_map(|s| {
            let service_type = s.child_text("serviceType")?;
            if !service_type.contains(kind) {
                return None;
            }
            let control = base.join(&s.child_text("controlURL")?).ok()?;
            Some(Service {
                service_type,
                control,
            })
        })
}

/// Read a device description fetched from `location`. The renderer is the
/// (possibly embedded) device with an AVTransport service, a MediaRenderer
/// first.
pub fn parse_description(root: &Element, location: &Url) -> Result<Description, String> {
    let base = match root.child_text("URLBase") {
        Some(b) => Url::parse(&b).map_err(|e| e.to_string())?,
        None => location.clone(),
    };
    let all = devices(root);
    let renderer = all
        .iter()
        .filter(|d| service(d, &base, AV_TRANSPORT).is_some())
        .max_by_key(|d| {
            d.child_text("deviceType")
                .is_some_and(|t| t.contains(":device:MediaRenderer:"))
        })
        .ok_or("the device has no AVTransport service")?;
    let udn = renderer
        .child_text("UDN")
        .map(|u| u.strip_prefix("uuid:").unwrap_or(&u).to_string())
        .filter(|u| valid_udn(u))
        .ok_or("the renderer has no usable UDN")?;
    let root_dev = all.first().copied().unwrap_or(renderer);
    // Sonos names the room on the root device.
    let name = root_dev
        .child_text("roomName")
        .or_else(|| renderer.child_text("friendlyName"))
        .or_else(|| root_dev.child_text("friendlyName"))
        .unwrap_or_else(|| udn.clone());
    let pick = |field: &str| {
        renderer
            .child_text(field)
            .or_else(|| root_dev.child_text(field))
            .unwrap_or_default()
    };
    Ok(Description {
        name: name.chars().take(80).collect(),
        manufacturer: pick("manufacturer").chars().take(80).collect(),
        model: pick("modelName").chars().take(80).collect(),
        av_transport: service(renderer, &base, AV_TRANSPORT).expect("checked"),
        rendering_control: service(renderer, &base, RENDERING_CONTROL),
        connection_manager: service(renderer, &base, CONNECTION_MANAGER),
        udn,
    })
}

/// The stream formats a renderer's `GetProtocolInfo` `Sink` list accepts,
/// most preferred first: FLAC (smallest), WAV, then L16.
pub fn formats_from_protocol_info(sink: &str) -> Vec<StreamFormat> {
    let mut found = Vec::new();
    for entry in sink.split(',') {
        let mut parts = entry.trim().splitn(4, ':');
        let (proto, _net, mime) = (parts.next(), parts.next(), parts.next());
        if !proto.is_some_and(|p| p.eq_ignore_ascii_case("http-get")) {
            continue;
        }
        let mime = mime
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let format = match mime.as_str() {
            "audio/flac" | "audio/x-flac" => StreamFormat::Flac,
            "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => StreamFormat::Wav,
            "audio/l16" => StreamFormat::L16,
            _ => continue,
        };
        if !found.contains(&format) {
            found.push(format);
        }
    }
    let rank = |f: &StreamFormat| match f {
        StreamFormat::Flac => 0,
        StreamFormat::Wav => 1,
        StreamFormat::L16 => 2,
    };
    found.sort_by_key(rank);
    found
}

/// The format to stream: the user's choice, else the best the renderer
/// lists, else WAV (which nearly every renderer plays).
pub fn pick_format(
    chosen: Option<StreamFormat>,
    supported: Option<&[StreamFormat]>,
) -> StreamFormat {
    chosen
        .or_else(|| supported.and_then(|s| s.first().copied()))
        .unwrap_or(StreamFormat::Wav)
}

/// The MIME type a renderer is told.
fn mime(format: StreamFormat, rate: u32) -> String {
    match format {
        StreamFormat::Flac => "audio/flac".into(),
        StreamFormat::Wav => "audio/wav".into(),
        StreamFormat::L16 => format!("audio/L16;rate={rate};channels={}", http_stream::CHANNELS),
    }
}

/// DIDL-Lite metadata for the stream (unescaped; it is escaped again as a
/// SOAP argument).
pub fn didl(url: &str, format: StreamFormat, rate: u32) -> String {
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">\
<item id=\"audio-ninja\" parentID=\"0\" restricted=\"1\"><dc:title>{TITLE}</dc:title>\
<upnp:class>object.item.audioItem.audioBroadcast</upnp:class>\
<res protocolInfo=\"http-get:*:{}:*\">{}</res></item></DIDL-Lite>",
        xml::escape(&mime(format, rate)),
        xml::escape(url)
    )
}

/// What the user can set per renderer (saved in the setup).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RendererSettings {
    /// How much the renderer buffers; the rest of it beyond 200 ms is the
    /// sink's latency.
    pub buffer_ms: u32,
    /// The stream format; `None` picks from what the renderer lists.
    pub format: Option<StreamFormat>,
}

impl Default for RendererSettings {
    fn default() -> Self {
        Self {
            buffer_ms: DEFAULT_BUFFER_MS,
            format: None,
        }
    }
}

/// A renderer as remembered between runs, so that saved zones work before
/// it is found again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RememberedRenderer {
    pub udn: String,
    pub name: String,
    pub location: String,
    #[serde(flatten)]
    pub settings: RendererSettings,
}

/// What the controller is doing with a renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayState {
    Idle,
    Starting,
    Playing,
    Error,
}

/// A renderer's state, for the API.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RendererStatus {
    /// The sink id, `dlna:<udn>`.
    pub id: String,
    pub udn: String,
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub address: Option<IpAddr>,
    /// Answered the last searches.
    pub online: bool,
    pub buffer_ms: u32,
    /// The part of `buffer_ms` not made up by sending early: how long after
    /// the timeline the renderer is heard.
    pub latency_ms: u32,
    /// The chosen format, or `None` for automatic.
    pub format: Option<StreamFormat>,
    /// What the renderer lists (empty if unknown).
    pub supported_formats: Vec<StreamFormat>,
    /// The format it was last told to play.
    pub playing_format: Option<StreamFormat>,
    pub state: PlayState,
    pub last_error: Option<String>,
    /// A sink is open (the renderer is in a zone and audio runs).
    pub in_use: bool,
    /// Connections to its stream now.
    pub clients: usize,
    pub has_volume: bool,
}

struct EntryState {
    desc: Option<Description>,
    location: String,
    address: Option<IpAddr>,
    name: String,
    online: bool,
    last_seen: Option<Instant>,
    max_age: Duration,
    settings: RendererSettings,
    formats: Option<Vec<StreamFormat>>,
    opens: usize,
    closed_at: Instant,
    controller: bool,
    restart: bool,
    rate: u32,
    play: PlayState,
    playing_format: Option<StreamFormat>,
    last_error: Option<String>,
}

struct Entry {
    udn: String,
    state: Mutex<EntryState>,
    wake: Condvar,
}

impl Entry {
    fn new(udn: &str, location: String, name: String, settings: RendererSettings) -> Arc<Self> {
        let address = Url::parse(&location).ok().and_then(|u| u.ip());
        Arc::new(Self {
            udn: udn.to_string(),
            state: Mutex::new(EntryState {
                desc: None,
                location,
                address,
                name,
                online: false,
                last_seen: None,
                max_age: Duration::from_secs(1800),
                settings,
                formats: None,
                opens: 0,
                closed_at: Instant::now(),
                controller: false,
                restart: false,
                rate: 0,
                play: PlayState::Idle,
                playing_format: None,
                last_error: None,
            }),
            wake: Condvar::new(),
        })
    }

    fn sink_id(&self) -> String {
        format!("{PREFIX}{}", self.udn)
    }
}

/// Lead for a renderer buffering `buffer_ms`, as the HTTP stream computes it.
fn latency_ms(buffer_ms: u32) -> u32 {
    let lead = (i64::from(buffer_ms) * 1_000_000).min(http_stream::MAX_LEAD_NS) / 1_000_000;
    buffer_ms - lead as u32
}

/// The renderers this process knows, found and remembered.
pub struct DlnaServer {
    hub: Arc<StreamHub>,
    search_target: SocketAddr,
    entries: Mutex<HashMap<String, Arc<Entry>>>,
    /// Devices on the network can reach the daemon's HTTP port.
    reachable: AtomicBool,
    search_now: Mutex<bool>,
    search_wake: Condvar,
    discovering: AtomicBool,
    stop_grace_ms: AtomicU64,
    reconnect_after_ms: AtomicU64,
}

/// Said when a renderer elsewhere cannot reach the stream.
pub const UNREACHABLE: &str = "the daemon listens on this computer only, so the renderer cannot \
fetch the stream; start it with --bind 0.0.0.0 (or set bind in [api]) to let devices on the network reach it";

impl DlnaServer {
    /// A server that searches at `search_target` (normally [`ssdp::MULTICAST`]).
    pub fn new(hub: Arc<StreamHub>, search_target: SocketAddr) -> Arc<Self> {
        Arc::new(Self {
            hub,
            search_target,
            entries: Mutex::new(HashMap::new()),
            reachable: AtomicBool::new(false),
            search_now: Mutex::new(false),
            search_wake: Condvar::new(),
            discovering: AtomicBool::new(false),
            stop_grace_ms: AtomicU64::new(STOP_GRACE.as_millis() as u64),
            reconnect_after_ms: AtomicU64::new(RECONNECT_AFTER.as_millis() as u64),
        })
    }

    /// Change how long a closed sink waits before `Stop`, and how long a
    /// renderer may go without fetching the stream before it is started
    /// again (shorter in tests).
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

    /// Whether devices on the network can reach the daemon's HTTP port
    /// (the API listens beyond loopback).
    pub fn set_network_reachable(&self, reachable: bool) {
        self.reachable.store(reachable, Ordering::Release);
    }

    pub fn network_reachable(&self) -> bool {
        self.reachable.load(Ordering::Acquire)
    }

    fn entry(&self, udn: &str) -> Option<Arc<Entry>> {
        lock(&self.entries).get(udn).cloned()
    }

    fn entries(&self) -> Vec<Arc<Entry>> {
        let mut v: Vec<_> = lock(&self.entries).values().cloned().collect();
        v.sort_by(|a, b| a.udn.cmp(&b.udn));
        v
    }

    /// Every known renderer as a sink.
    pub fn renderers(&self) -> Vec<SinkInfo> {
        self.entries().iter().map(|e| self.info(e)).collect()
    }

    fn info(&self, e: &Entry) -> SinkInfo {
        let st = lock(&e.state);
        let mut name = format!("{} (DLNA, stereo zone", st.name);
        if !st.online {
            name.push_str(", not seen");
        }
        name.push(')');
        SinkInfo {
            id: e.sink_id(),
            name,
            kind: SinkKind::Dlna,
            channels: http_stream::CHANNELS,
            capabilities: SinkCapabilities {
                discrete_channels: false,
                max_channels: http_stream::CHANNELS,
                sample_rates: http_stream::SAMPLE_RATES.to_vec(),
                stereo_zone: true,
            },
            // Renderers run on their own clocks.
            clock_domain: e.sink_id(),
            is_default: false,
            codec: None,
            local: None,
        }
    }

    pub fn probe(&self, udn: &str) -> Result<SinkInfo, SinkError> {
        let e = self.entry(udn).ok_or_else(|| {
            SinkError::NotFound(format!("{PREFIX}{udn} (no such renderer found)"))
        })?;
        Ok(self.info(&e))
    }

    /// The renderer's state.
    pub fn status(&self, udn: &str) -> Option<RendererStatus> {
        let e = self.entry(udn)?;
        let stream = self.hub.get(&e.sink_id());
        let st = lock(&e.state);
        let desc = st.desc.as_ref();
        Some(RendererStatus {
            id: e.sink_id(),
            udn: e.udn.clone(),
            name: st.name.clone(),
            manufacturer: desc.map(|d| d.manufacturer.clone()).unwrap_or_default(),
            model: desc.map(|d| d.model.clone()).unwrap_or_default(),
            address: st.address,
            online: st.online,
            buffer_ms: st.settings.buffer_ms,
            latency_ms: latency_ms(st.settings.buffer_ms),
            format: st.settings.format,
            supported_formats: st.formats.clone().unwrap_or_default(),
            playing_format: st.playing_format,
            state: st.play,
            last_error: st.last_error.clone(),
            in_use: st.opens > 0,
            clients: stream.map_or(0, |s| s.clients()),
            has_volume: desc.is_some_and(|d| d.rendering_control.is_some()),
        })
    }

    pub fn statuses(&self) -> Vec<RendererStatus> {
        self.entries()
            .iter()
            .filter_map(|e| self.status(&e.udn))
            .collect()
    }

    /// Change a renderer's settings. A changed format restarts it; a changed
    /// buffer applies when its sink next opens.
    pub fn set_settings(&self, udn: &str, settings: RendererSettings) -> Result<(), String> {
        if settings.buffer_ms > http_stream::MAX_BUFFER_MS {
            return Err(format!(
                "buffer_ms is at most {}",
                http_stream::MAX_BUFFER_MS
            ));
        }
        let e = self
            .entry(udn)
            .ok_or_else(|| format!("no renderer {udn}"))?;
        if let Some(s) = self.hub.get(&e.sink_id()) {
            s.set_buffer_ms(settings.buffer_ms);
        }
        let mut st = lock(&e.state);
        if st.settings.format != settings.format {
            st.restart = true;
        }
        st.settings = settings;
        drop(st);
        e.wake.notify_all();
        Ok(())
    }

    /// What to save for a renderer.
    pub fn remembered(&self, udn: &str) -> Option<RememberedRenderer> {
        let e = self.entry(udn)?;
        let st = lock(&e.state);
        Some(RememberedRenderer {
            udn: e.udn.clone(),
            name: st.name.clone(),
            location: st.location.clone(),
            settings: st.settings.clone(),
        })
    }

    /// Know a renderer from the setup before it is found. Its description is
    /// fetched from `location` when it is used.
    pub fn remember(&self, r: &RememberedRenderer) -> Result<(), String> {
        if !valid_udn(&r.udn) {
            return Err(format!("bad renderer id {:?}", r.udn));
        }
        Url::parse(&r.location).map_err(|e| e.to_string())?;
        let mut entries = lock(&self.entries);
        match entries.get(&r.udn) {
            Some(e) => lock(&e.state).settings = r.settings.clone(),
            None => {
                entries.insert(
                    r.udn.clone(),
                    Entry::new(
                        &r.udn,
                        r.location.clone(),
                        r.name.clone(),
                        r.settings.clone(),
                    ),
                );
            }
        }
        Ok(())
    }

    /// Open the renderer's sink: register its stream, open the stream's
    /// sink, and have the controller start the renderer.
    pub fn open(self: &Arc<Self>, udn: &str, sample_rate: u32) -> Result<DlnaSink, SinkError> {
        let e = self.entry(udn).ok_or_else(|| {
            SinkError::NotFound(format!("{PREFIX}{udn} (no such renderer found)"))
        })?;
        let buffer_ms = lock(&e.state).settings.buffer_ms;
        let stream = self.hub.register(&e.sink_id(), buffer_ms);
        let inner = stream.open(sample_rate)?;
        let info = self.info(&e);
        let spawn = {
            let mut st = lock(&e.state);
            st.opens += 1;
            if st.rate != sample_rate {
                st.rate = sample_rate;
                st.restart = true;
            }
            !std::mem::replace(&mut st.controller, true)
        };
        if spawn {
            let (server, entry) = (self.clone(), e.clone());
            std::thread::Builder::new()
                .name("audio-ninja-dlna".into())
                .spawn(move || server.control(&entry, &stream))
                .map_err(|err| SinkError::Open {
                    id: info.id.clone(),
                    reason: err.to_string(),
                })?;
        }
        e.wake.notify_all();
        Ok(DlnaSink {
            inner,
            info,
            entry: e,
        })
    }

    /// Ensure the renderer's description (and format list) is known.
    fn describe(&self, e: &Entry) -> Result<Description, String> {
        let location = {
            let st = lock(&e.state);
            if let Some(d) = &st.desc {
                return Ok(d.clone());
            }
            st.location.clone()
        };
        let (desc, formats) = fetch(&location)?;
        if desc.udn != e.udn {
            return Err(format!(
                "the device at {location} is now {}, not this renderer",
                desc.udn
            ));
        }
        let mut st = lock(&e.state);
        st.name.clone_from(&desc.name);
        st.formats = formats;
        st.desc = Some(desc.clone());
        Ok(desc)
    }

    /// Point the renderer at its stream and start it.
    fn start(&self, e: &Entry, stream: &Arc<Stream>) -> Result<StreamFormat, String> {
        let address = lock(&e.state)
            .address
            .ok_or("the renderer's address is not known")?;
        if !address.is_loopback() && !self.network_reachable() {
            return Err(UNREACHABLE.into());
        }
        let desc = self.describe(e)?;
        let (chosen, formats, rate) = {
            let st = lock(&e.state);
            (st.settings.format, st.formats.clone(), st.rate)
        };
        let format = pick_format(chosen, formats.as_deref());
        let token = stream.issue_token(address);
        let path = http_stream::stream_path(&e.sink_id(), format, &token);
        let url = self
            .hub
            .url_toward(address, &path)
            .map_err(|err| format!("no route to the renderer: {err}"))?;
        let meta = didl(&url, format, rate);
        let av = &desc.av_transport;
        let set = |svc: &Service| {
            http::soap_call(
                &svc.control,
                &svc.service_type,
                "SetAVTransportURI",
                &[
                    ("InstanceID", "0"),
                    ("CurrentURI", &url),
                    ("CurrentURIMetaData", &meta),
                ],
            )
        };
        if let Err(first) = set(av) {
            // Some renderers refuse a new URI while playing: stop and retry once.
            debug!(
                "DLNA {}: SetAVTransportURI failed ({first}); stopping and retrying",
                e.udn
            );
            let _ = stop(av);
            set(av).map_err(|err| format!("SetAVTransportURI: {err}"))?;
        }
        http::soap_call(
            &av.control,
            &av.service_type,
            "Play",
            &[("InstanceID", "0"), ("Speed", "1")],
        )
        .map_err(|err| format!("Play: {err}"))?;
        Ok(format)
    }

    /// The controller of one renderer in use. Runs until its sink has been
    /// closed for the stop grace (3 s unless changed), then stops the renderer.
    fn control(&self, e: &Arc<Entry>, stream: &Arc<Stream>) {
        let mut started: Option<Instant> = None;
        let mut backoff = Duration::from_secs(1);
        let mut next_try = Instant::now();
        let (grace, reconnect) = (self.stop_grace(), self.reconnect_after());
        let mut st = lock(&e.state);
        loop {
            let now = Instant::now();
            if st.opens == 0 {
                let closed = now.duration_since(st.closed_at);
                if closed >= grace {
                    st.controller = false;
                    st.play = PlayState::Idle;
                    st.playing_format = None;
                    let desc = st.desc.clone();
                    drop(st);
                    stream.revoke_tokens();
                    if let (Some(_), Some(d)) = (started, desc) {
                        if let Err(err) = stop(&d.av_transport) {
                            debug!("DLNA {}: Stop failed: {err}", e.udn);
                        }
                    }
                    return;
                }
                st = e
                    .wake
                    .wait_timeout(st, grace - closed)
                    .map(|(g, _)| g)
                    .unwrap_or_else(|p| p.into_inner().0);
                continue;
            }
            let dropped = started
                .is_some_and(|at| stream.clients() == 0 && now.duration_since(at) >= reconnect);
            let restart = std::mem::take(&mut st.restart);
            if (started.is_none() || dropped || restart) && now >= next_try {
                if dropped {
                    info!(
                        "DLNA {}: the renderer is not fetching the stream; starting it again",
                        e.udn
                    );
                }
                st.play = PlayState::Starting;
                drop(st);
                let result = self.start(e, stream);
                st = lock(&e.state);
                match result {
                    Ok(format) => {
                        started = Some(Instant::now());
                        backoff = Duration::from_secs(1);
                        st.play = PlayState::Playing;
                        st.playing_format = Some(format);
                        st.last_error = None;
                    }
                    Err(err) => {
                        if st.last_error.as_deref() != Some(err.as_str()) {
                            warn!("DLNA {}: {err}", e.udn);
                        }
                        started = None;
                        next_try = Instant::now() + backoff;
                        backoff = (backoff * 2).min(MAX_BACKOFF);
                        st.play = PlayState::Error;
                        st.last_error = Some(err);
                        // A bad description may be stale (new address, new
                        // firmware): read it again next time.
                        st.desc = None;
                    }
                }
                continue;
            } else if restart {
                st.restart = true; // still backing off
            }
            let wait = next_try
                .saturating_duration_since(now)
                .clamp(Duration::from_millis(50), Duration::from_secs(1));
            st = e
                .wake
                .wait_timeout(st, wait)
                .map(|(g, _)| g)
                .unwrap_or_else(|p| p.into_inner().0);
        }
    }

    fn rendering_control(&self, udn: &str) -> Result<Service, String> {
        let e = self
            .entry(udn)
            .ok_or_else(|| format!("no renderer {udn}"))?;
        self.describe(&e)?
            .rendering_control
            .ok_or_else(|| "the renderer has no volume control".to_string())
    }

    /// The renderer's master volume, 0–100. Blocks on the network.
    pub fn volume(&self, udn: &str) -> Result<u8, String> {
        let rc = self.rendering_control(udn)?;
        let reply = http::soap_call(
            &rc.control,
            &rc.service_type,
            "GetVolume",
            &[("InstanceID", "0"), ("Channel", "Master")],
        )
        .map_err(|e| format!("GetVolume: {e}"))?;
        reply
            .child_text("CurrentVolume")
            .and_then(|v| v.parse::<u32>().ok())
            .map(|v| v.min(100) as u8)
            .ok_or_else(|| "GetVolume: no CurrentVolume in the reply".into())
    }

    /// Set the renderer's master volume, 0–100. Blocks on the network.
    pub fn set_volume(&self, udn: &str, volume: u8) -> Result<(), String> {
        if volume > 100 {
            return Err("volume is 0-100".into());
        }
        let rc = self.rendering_control(udn)?;
        http::soap_call(
            &rc.control,
            &rc.service_type,
            "SetVolume",
            &[
                ("InstanceID", "0"),
                ("Channel", "Master"),
                ("DesiredVolume", &volume.to_string()),
            ],
        )
        .map(|_| ())
        .map_err(|e| format!("SetVolume: {e}"))
    }

    /// Search once and update the renderers. Blocks for a few seconds.
    pub fn search(&self) -> std::io::Result<usize> {
        let hits = ssdp::search(self.search_target, SEARCH_WAIT)?;
        let now = Instant::now();
        let mut found = 0;
        for hit in &hits {
            // The renderer this process is itself (a receiver) is not a
            // speaker to send to.
            if crate::receiver::dlna::is_own_udn(&hit.udn) {
                continue;
            }
            let Ok(url) = Url::parse(&hit.location) else {
                continue;
            };
            // Only fetch descriptions from the device that answered.
            if url.ip() != Some(hit.from) {
                debug!(
                    "DLNA: ignoring {} from {}: its location is on another host",
                    hit.location, hit.from
                );
                continue;
            }
            let known = lock(&self.entries)
                .values()
                .find(|e| {
                    let st = lock(&e.state);
                    st.location == hit.location && st.desc.is_some()
                })
                .cloned();
            let entry = match known {
                Some(e) => e,
                None => match fetch(&hit.location) {
                    Ok((desc, formats)) => {
                        let mut entries = lock(&self.entries);
                        let e = entries
                            .entry(desc.udn.clone())
                            .or_insert_with(|| {
                                info!("DLNA renderer found: {} ({})", desc.name, desc.udn);
                                Entry::new(
                                    &desc.udn,
                                    hit.location.clone(),
                                    desc.name.clone(),
                                    RendererSettings::default(),
                                )
                            })
                            .clone();
                        let mut st = lock(&e.state);
                        st.location.clone_from(&hit.location);
                        st.address = Some(hit.from);
                        st.name.clone_from(&desc.name);
                        st.formats = formats;
                        st.desc = Some(desc);
                        drop(st);
                        e
                    }
                    Err(err) => {
                        debug!("DLNA: cannot read {}: {err}", hit.location);
                        continue;
                    }
                },
            };
            let mut st = lock(&entry.state);
            st.online = true;
            st.last_seen = Some(now);
            st.max_age = hit.max_age;
            found += 1;
        }
        for e in self.entries() {
            let mut st = lock(&e.state);
            if st
                .last_seen
                .is_some_and(|t| now.duration_since(t) > st.max_age.min(SEARCH_INTERVAL * 3))
            {
                st.online = false;
            }
        }
        Ok(found)
    }

    /// Search every [`SEARCH_INTERVAL`], and at once when asked
    /// ([`DlnaServer::search_soon`]), on a thread of its own.
    pub fn start_discovery(self: &Arc<Self>) {
        if self.discovering.swap(true, Ordering::AcqRel) {
            return;
        }
        let server = self.clone();
        std::thread::Builder::new()
            .name("audio-ninja-ssdp".into())
            .spawn(move || loop {
                if let Err(e) = server.search() {
                    warn!("DLNA: SSDP search failed: {e}");
                }
                let mut now = lock(&server.search_now);
                if !*now {
                    now = server
                        .search_wake
                        .wait_timeout(now, SEARCH_INTERVAL)
                        .map(|(g, _)| g)
                        .unwrap_or_else(|p| p.into_inner().0);
                }
                *now = false;
            })
            .expect("spawn SSDP thread");
    }

    /// Ask the discovery thread to search now.
    pub fn search_soon(&self) {
        *lock(&self.search_now) = true;
        self.search_wake.notify_all();
    }

    pub fn discovering(&self) -> bool {
        self.discovering.load(Ordering::Acquire)
    }
}

/// Fetch and read a description, and the renderer's format list.
fn fetch(location: &str) -> Result<(Description, Option<Vec<StreamFormat>>), String> {
    let url = Url::parse(location).map_err(|e| e.to_string())?;
    let root = http::get_xml(&url).map_err(|e| format!("device description: {e}"))?;
    let desc = parse_description(&root, &url)?;
    let formats = desc.connection_manager.as_ref().and_then(|cm| {
        http::soap_call(&cm.control, &cm.service_type, "GetProtocolInfo", &[])
            .ok()
            .and_then(|r| r.child_text("Sink"))
            .map(|s| formats_from_protocol_info(&s))
    });
    Ok((desc, formats))
}

fn stop(av: &Service) -> Result<Element, HttpError> {
    http::soap_call(
        &av.control,
        &av.service_type,
        "Stop",
        &[("InstanceID", "0")],
    )
}

/// A renderer's sink: the HTTP stream sink it plays, under its own id.
pub struct DlnaSink {
    inner: HttpStreamSink,
    info: SinkInfo,
    entry: Arc<Entry>,
}

impl SpeakerSink for DlnaSink {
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

impl Drop for DlnaSink {
    fn drop(&mut self) {
        let mut st = lock(&self.entry.state);
        st.opens = st.opens.saturating_sub(1);
        st.closed_at = Instant::now();
        drop(st);
        self.entry.wake.notify_all();
    }
}

static SERVER: OnceLock<Arc<DlnaServer>> = OnceLock::new();

/// Make `server` the one `dlna:` sink ids refer to. Only the first call
/// takes effect.
pub fn install(server: Arc<DlnaServer>) -> Result<(), Arc<DlnaServer>> {
    SERVER.set(server)
}

pub fn installed() -> Option<&'static Arc<DlnaServer>> {
    SERVER.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_udns() {
        assert!(valid_udn("RINCON_000E58A0B1C201400_MR"));
        assert!(valid_udn("5f9ec1b3-ed59-79bb-4530-745bdbe1f4a0"));
        assert!(!valid_udn(""));
        assert!(!valid_udn("a/b"));
        assert!(!valid_udn(&"a".repeat(129)));
    }

    #[test]
    fn test_protocol_info_formats() {
        let sink =
            "http-get:*:audio/mpeg:*,http-get:*:audio/L16;rate=48000;channels=2:DLNA.ORG_PN=LPCM,\
http-get:*:audio/x-wav:*,rtsp-rtp-udp:*:audio/flac:*,http-get:*:audio/flac:*";
        assert_eq!(
            formats_from_protocol_info(sink),
            [StreamFormat::Flac, StreamFormat::Wav, StreamFormat::L16]
        );
        assert!(formats_from_protocol_info("http-get:*:audio/mpeg:*").is_empty());
        assert_eq!(formats_from_protocol_info(""), []);
    }

    #[test]
    fn test_pick_format() {
        let l16 = [StreamFormat::L16];
        assert_eq!(pick_format(None, None), StreamFormat::Wav);
        assert_eq!(pick_format(None, Some(&l16)), StreamFormat::L16);
        assert_eq!(pick_format(None, Some(&[])), StreamFormat::Wav);
        assert_eq!(
            pick_format(Some(StreamFormat::Flac), Some(&l16)),
            StreamFormat::Flac
        );
    }

    #[test]
    fn test_didl_is_well_formed() {
        let d = didl(
            "http://10.0.0.5:8080/stream/dlna:x.l16?t=a&b",
            StreamFormat::L16,
            44_100,
        );
        let root = xml::parse(&d).unwrap();
        let res = root.find("res").unwrap();
        assert_eq!(res.text(), "http://10.0.0.5:8080/stream/dlna:x.l16?t=a&b");
        assert_eq!(
            res.attr("protocolInfo"),
            Some("http-get:*:audio/L16;rate=44100;channels=2:*")
        );
        assert_eq!(root.find("title").unwrap().text(), TITLE);
    }

    #[test]
    fn test_latency_beyond_the_lead() {
        assert_eq!(latency_ms(2000), 1800);
        assert_eq!(latency_ms(150), 0);
    }
}
