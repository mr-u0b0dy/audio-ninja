// SPDX-License-Identifier: Apache-2.0

//! Playing network streams: `POST /api/v1/transport/load-url`.
//!
//! [`HttpConnector`] is the daemon's [`StreamConnector`]: it fetches the URL
//! with reqwest on the daemon's runtime (asking for ICY metadata, following
//! redirects) and hands the body to the stream reader thread
//! (`audio_ninja::netstream`) through a bounded channel. A connection that
//! sends nothing for [`STALL_TIMEOUT`] counts as dropped, so the reader
//! reconnects.
//!
//! Servers that answer with the old SHOUTcast v1 status line (`ICY 200 OK`)
//! instead of HTTP are not supported; Icecast and SHOUTcast v2 answer HTTP.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tracing::warn;

use audio_ninja::decode::MediaInfo;
use audio_ninja::netstream::{
    Connection, NetStream, NetStreamOptions, NetStreamStatus, StreamConnector, DEFAULT_BUFFER_MS,
    MAX_BUFFER_MS, MIN_BUFFER_MS,
};

use audio_ninja::receiver::may_fetch;

use crate::AppState;

/// Longest wait for a server to answer.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// A connection that sends nothing for this long counts as dropped.
pub const STALL_TIMEOUT: Duration = Duration::from_secs(15);
/// How often a waiting fetch checks whether the stream was dropped.
const STOP_POLL: Duration = Duration::from_millis(200);
/// Body chunks in flight between the fetch and the reader thread.
const CHUNKS_IN_FLIGHT: usize = 32;
/// Beyond the buffer itself, how long loading waits for it to fill.
const FILL_GRACE: Duration = Duration::from_secs(5);
/// Redirects followed for a URL another device sent.
const MAX_REDIRECTS: usize = 5;

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

/// Check that `url` is an `http` or `https` URL.
pub fn check_url(url: &str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("invalid URL {url}: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        other => Err(format!(
            "only http and https URLs can be played, not {other}"
        )),
    }
}

/// The client that `builder` describes. On a system without any certificates
/// (a small one that lacks `ca-certificates`) reqwest makes none at all; then
/// it is one that trusts nobody, so `http` works and `https` doesn't.
pub fn http_client(
    builder: impl Fn() -> reqwest::ClientBuilder,
) -> Result<reqwest::Client, String> {
    builder()
        .build()
        .or_else(|e| {
            warn!("https addresses can't be opened: {e:?}");
            builder().tls_certs_only([]).build()
        })
        .map_err(|e| e.to_string())
}

/// Fetches one URL over HTTP(S) for the stream reader.
pub struct HttpConnector {
    url: reqwest::Url,
    client: reqwest::Client,
    rt: Handle,
}

impl HttpConnector {
    /// `rt`: the runtime the fetches run on.
    pub fn new(url: reqwest::Url, rt: Handle) -> Result<Self, String> {
        let client = http_client(|| {
            reqwest::Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .user_agent(concat!("AudioNinja/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self { url, client, rt })
    }

    /// Like [`HttpConnector::new`], for a URL that another device sent
    /// (`receivers`): nothing that `sender` may not have fetched
    /// ([`may_fetch`]) is connected to, whether the URL names it, a name
    /// resolves to it or a redirect leads to it. No proxy is used, because
    /// the proxy would do the resolving.
    pub fn for_sender(url: reqwest::Url, rt: Handle, sender: IpAddr) -> Result<Self, String> {
        let allowed = Arc::new(move |ip| may_fetch(sender, ip));
        let client = client_for(&url, allowed, MAX_REDIRECTS)?;
        Ok(Self { url, client, rt })
    }
}

/// Which addresses may be connected to.
pub type Allowed = Arc<dyn Fn(IpAddr) -> bool + Send + Sync>;

/// A client for `url`, which another device sent, that connects only to
/// addresses that are `allowed` (see [`HttpConnector::for_sender`]).
pub fn client_for(
    url: &reqwest::Url,
    allowed: Allowed,
    max_redirects: usize,
) -> Result<reqwest::Client, String> {
    if !allows_url(&*allowed, url) {
        return Err(refusal(url));
    }
    http_client(|| {
        let to = allowed.clone();
        let redirects = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > max_redirects {
                attempt.error("too many redirects")
            } else if !allows_url(&*to, attempt.url()) {
                let why = refusal(attempt.url());
                attempt.error(why)
            } else {
                attempt.follow()
            }
        });
        reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .user_agent(concat!("AudioNinja/", env!("CARGO_PKG_VERSION")))
            .no_proxy()
            .redirect(redirects)
            .dns_resolver(Arc::new(SenderResolver {
                allowed: allowed.clone(),
            }))
    })
}

fn refusal(url: &reqwest::Url) -> String {
    format!(
        "{} is an address another device may not have this computer fetch from",
        url.host_str().unwrap_or("the URL")
    )
}

/// Whether `sender` may have `url` fetched, as far as its host is an
/// address; names are checked when they are resolved.
pub fn may_fetch_url(sender: IpAddr, url: &reqwest::Url) -> bool {
    allows_url(&|ip| may_fetch(sender, ip), url)
}

fn allows_url(allowed: &dyn Fn(IpAddr) -> bool, url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    match host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        Ok(ip) => allowed(ip),
        Err(_) => true,
    }
}

/// Resolves names, leaving out addresses that are not `allowed`.
struct SenderResolver {
    allowed: Allowed,
}

impl reqwest::dns::Resolve for SenderResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allowed = self.allowed.clone();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|a| allowed(a.ip()))
                .collect();
            if found.is_empty() {
                return Err(format!(
                    "{} has no address another device may have this computer fetch from",
                    name.as_str()
                )
                .into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

struct Head {
    content_type: Option<String>,
    icy_metaint: Option<usize>,
    icy_name: Option<String>,
    length: Option<u64>,
}

impl StreamConnector for HttpConnector {
    fn connect(&mut self, stop: &Arc<AtomicBool>) -> Result<Connection, String> {
        let (head_tx, head_rx) = std::sync::mpsc::sync_channel::<Result<Head, String>>(1);
        let (tx, rx) = mpsc::channel::<Result<bytes::Bytes, String>>(CHUNKS_IN_FLIGHT);
        let request = self
            .client
            .get(self.url.clone())
            .header("Icy-MetaData", "1");
        let stop_fetch = stop.clone();

        self.rt.spawn(async move {
            let resp = match tokio::time::timeout(CONNECT_TIMEOUT, request.send()).await {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => {
                    let _ = head_tx.send(Err(e.to_string()));
                    return;
                }
                Err(_) => {
                    let _ = head_tx.send(Err("the server did not answer".into()));
                    return;
                }
            };
            if !resp.status().is_success() {
                let _ = head_tx.send(Err(format!("the server answered {}", resp.status())));
                return;
            }
            let header = |name: &str| {
                resp.headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_string())
            };
            let head = Head {
                content_type: header("content-type"),
                icy_metaint: header("icy-metaint").and_then(|v| v.parse().ok()),
                icy_name: header("icy-name"),
                length: resp.content_length(),
            };
            if head_tx.send(Ok(head)).is_err() {
                return;
            }

            let mut body = resp.bytes_stream();
            let mut last_data = Instant::now();
            loop {
                if stop_fetch.load(Ordering::Relaxed) {
                    return;
                }
                match tokio::time::timeout(STOP_POLL, body.next()).await {
                    Ok(Some(Ok(chunk))) => {
                        last_data = Instant::now();
                        if tx.send(Ok(chunk)).await.is_err() {
                            return;
                        }
                    }
                    Ok(Some(Err(e))) => {
                        let _ = tx.send(Err(e.to_string())).await;
                        return;
                    }
                    // End of the body: dropping `tx` ends the reader.
                    Ok(None) => return,
                    Err(_) if last_data.elapsed() >= STALL_TIMEOUT => {
                        let _ = tx
                            .send(Err(format!("no data for {} s", STALL_TIMEOUT.as_secs())))
                            .await;
                        return;
                    }
                    Err(_) => {}
                }
            }
        });

        let head = head_rx
            .recv_timeout(CONNECT_TIMEOUT + Duration::from_secs(1))
            .map_err(|_| "the server did not answer".to_string())??;
        Ok(Connection {
            reader: Box::new(ChunkReader {
                rx,
                chunk: bytes::Bytes::new(),
            }),
            content_type: head.content_type,
            icy_metaint: head.icy_metaint,
            icy_name: head.icy_name,
            length: head.length,
        })
    }
}

/// The body as a blocking reader, for the stream reader thread.
struct ChunkReader {
    rx: mpsc::Receiver<Result<bytes::Bytes, String>>,
    chunk: bytes::Bytes,
}

impl std::io::Read for ChunkReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.chunk.is_empty() {
            match self.rx.blocking_recv() {
                Some(Ok(c)) => self.chunk = c,
                Some(Err(e)) => return Err(std::io::Error::other(e)),
                None => return Ok(0),
            }
        }
        let n = buf.len().min(self.chunk.len());
        buf[..n].copy_from_slice(&self.chunk.split_to(n));
        Ok(n)
    }
}

/// Open `url` and wait (bounded) for its buffer to fill. Blocking: call it
/// off the async runtime, with `rt` a handle to it.
pub fn open_url(url: &str, buffer_ms: u32, rt: Handle) -> Result<NetStream, String> {
    let connector = HttpConnector::new(check_url(url)?, rt)?;
    let opts = NetStreamOptions {
        buffer_ms,
        ..Default::default()
    };
    open_and_fill(url, connector, opts)
}

/// Like [`open_url`], for a URL that `sender` sent: a track with an end
/// (`finite`) or a live stream, from `start_ms` on.
pub fn open_for_sender(
    url: &str,
    sender: IpAddr,
    finite: bool,
    start_ms: u64,
    rt: Handle,
) -> Result<NetStream, String> {
    let connector = HttpConnector::for_sender(check_url(url)?, rt, sender)?;
    let opts = NetStreamOptions {
        finite,
        start_ms,
        ..Default::default()
    };
    open_and_fill(url, connector, opts)
}

fn open_and_fill(
    url: &str,
    connector: HttpConnector,
    opts: NetStreamOptions,
) -> Result<NetStream, String> {
    let buffer_ms = opts.buffer_ms;
    let stream = NetStream::open(url, Box::new(connector), opts).map_err(|e| e.to_string())?;
    let give_up = Instant::now() + Duration::from_millis(buffer_ms as u64) + FILL_GRACE;
    while !stream.ready() && Instant::now() < give_up {
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(stream)
}

/// Open `url` and load it into the engine (stopped until Play).
pub async fn load_url(
    state: &AppState,
    url: &str,
    buffer_ms: u32,
) -> Result<(MediaInfo, NetStreamStatus), String> {
    let audio = state.engine.read().await.audio();
    let rt = Handle::current();
    let url = url.to_string();
    let (info, status) = tokio::task::spawn_blocking(move || {
        let stream = open_url(&url, buffer_ms, rt)?;
        let status = stream.status();
        audio.load_stream(stream).map(|info| (info, status))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok((info, status))
}

#[derive(Deserialize)]
pub struct LoadUrlRequest {
    pub url: String,
    /// Audio buffered before playing, 200–30000 ms (default 2000).
    pub buffer_ms: Option<u32>,
}

/// Check a requested buffer length.
pub fn check_buffer_ms(ms: Option<u32>) -> Result<u32, String> {
    let ms = ms.unwrap_or(DEFAULT_BUFFER_MS);
    if (MIN_BUFFER_MS..=MAX_BUFFER_MS).contains(&ms) {
        Ok(ms)
    } else {
        Err(format!(
            "buffer_ms must be {MIN_BUFFER_MS}–{MAX_BUFFER_MS}, not {ms}"
        ))
    }
}

/// POST /api/v1/transport/load-url - Load an HTTP(S) or Icecast stream
pub async fn load_url_route(
    State(state): State<AppState>,
    Json(req): Json<LoadUrlRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let buffer_ms =
        check_buffer_ms(req.buffer_ms).map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
    check_url(&req.url).map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
    let (info, status) = load_url(&state, &req.url, buffer_ms).await.map_err(|e| {
        warn!("could not play {}: {e}", req.url);
        error(StatusCode::BAD_GATEWAY, e)
    })?;
    state.events.nudge();
    Ok(Json(serde_json::json!({
        "success": true,
        "status": "loaded",
        "url": req.url,
        "sample_rate": info.sample_rate,
        "channels": info.channels,
        "channel_labels": info.channel_labels,
        "codec": info.codec,
        "stream": status,
    })))
}
