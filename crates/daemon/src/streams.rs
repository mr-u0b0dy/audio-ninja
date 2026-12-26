// SPDX-License-Identifier: Apache-2.0

//! HTTP audio streams and stereo zones.
//!
//! - `GET /stream/{sink-id}.{wav|l16|flac}?t=<token>`: the stream itself, for
//!   players and renderers. It takes no bearer token: the stream token in
//!   the URL is its access check, so renderers the daemon instructs can
//!   fetch it.
//! - `GET /api/v1/streams`, `POST /api/v1/streams`,
//!   `DELETE /api/v1/streams/{name}`: list, make and remove `http:<name>`
//!   streams. Listed URLs carry each stream's share token.
//! - `GET /api/v1/zones`, `POST /api/v1/zones`: which stereo-zone sinks play
//!   a downmix of the whole layout.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use serde::{Deserialize, Serialize};

use audio_ninja::sink::http_stream::{
    self, stream_path, Stream, StreamError, StreamFormat, StreamHub, StreamStatus,
};

use crate::persist::HttpStreamConfig;
use crate::AppState;

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

/// The process's stream hub, installed on first use with the engine clock.
pub async fn hub(state: &AppState) -> &'static Arc<StreamHub> {
    if let Some(hub) = http_stream::installed() {
        return hub;
    }
    let clock: Arc<dyn audio_ninja::clock::Clock> = state.engine.read().await.audio().clock();
    let _ = http_stream::install(StreamHub::new(clock));
    http_stream::installed().expect("installed")
}

/// A stream as the API shows it.
#[derive(Serialize)]
pub struct StreamView {
    pub name: String,
    #[serde(flatten)]
    pub status: StreamStatus,
    /// Paths with the share token, one per format.
    pub paths: StreamUrls,
    /// Full URLs, built from the `Host` the request came in on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub urls: Option<StreamUrls>,
}

#[derive(Serialize)]
pub struct StreamUrls {
    pub wav: String,
    pub l16: String,
    pub flac: String,
}

impl StreamUrls {
    fn new(stream: &Stream, prefix: &str) -> Self {
        let p = |f| {
            format!(
                "{prefix}{}",
                stream_path(stream.sink_id(), f, stream.share_token())
            )
        };
        Self {
            wav: p(StreamFormat::Wav),
            l16: p(StreamFormat::L16),
            flac: p(StreamFormat::Flac),
        }
    }
}

fn view(stream: &Stream, host: Option<&str>) -> StreamView {
    StreamView {
        name: stream
            .sink_id()
            .strip_prefix(http_stream::PREFIX)
            .unwrap_or(stream.sink_id())
            .to_string(),
        status: stream.status(),
        paths: StreamUrls::new(stream, ""),
        urls: host.map(|h| StreamUrls::new(stream, &format!("http://{h}"))),
    }
}

fn host(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_graphic()))
}

/// GET /api/v1/streams - The HTTP audio streams
pub async fn list_streams(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<serde_json::Value> {
    let hub = hub(&state).await;
    let streams: Vec<StreamView> = hub
        .streams()
        .iter()
        .filter(|s| s.sink_id().starts_with(http_stream::PREFIX))
        .map(|s| view(s, host(&headers)))
        .collect();
    Json(serde_json::json!({ "streams": streams }))
}

#[derive(Deserialize)]
pub struct CreateStreamRequest {
    pub name: String,
    pub buffer_ms: Option<u32>,
}

/// POST /api/v1/streams - Make an `http:<name>` stream
pub async fn create_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateStreamRequest>,
) -> Result<(StatusCode, Json<StreamView>), ApiError> {
    let buffer_ms = req.buffer_ms.unwrap_or(http_stream::DEFAULT_BUFFER_MS);
    if buffer_ms > http_stream::MAX_BUFFER_MS {
        return Err(error(
            StatusCode::BAD_REQUEST,
            format!("buffer_ms is at most {}", http_stream::MAX_BUFFER_MS),
        ));
    }
    let stream = hub(&state)
        .await
        .add_stream(&req.name, buffer_ms)
        .map_err(|e| {
            let code = if e.contains("already exists") {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            error(code, e)
        })?;
    let saved = HttpStreamConfig {
        name: req.name.clone(),
        buffer_ms,
    };
    state
        .remember(move |cfg| {
            cfg.http_streams.retain(|s| s.name != saved.name);
            cfg.http_streams.push(saved);
        })
        .await;
    Ok((StatusCode::CREATED, Json(view(&stream, host(&headers)))))
}

/// DELETE /api/v1/streams/{name} - Remove a stream (and its zone)
pub async fn delete_stream(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = format!("{}{name}", http_stream::PREFIX);
    let hub = hub(&state).await;
    if hub.get(&id).is_none() {
        return Err(error(StatusCode::NOT_FOUND, format!("no stream {id}")));
    }
    let audio = state.engine.read().await.audio();
    let snap = audio.snapshot();
    if snap.zones.contains(&id) {
        let zones: Vec<String> = snap.zones.into_iter().filter(|z| *z != id).collect();
        let keep = zones.clone();
        run(move || audio.set_zones(zones)).await?;
        state.remember(move |cfg| cfg.zones = keep).await;
    }
    hub.remove(&id);
    state
        .remember(move |cfg| cfg.http_streams.retain(|s| s.name != name))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, Deserialize)]
pub struct ZonesBody {
    pub zones: Vec<String>,
    /// Zones that may not play, and why (a DLNA renderer that cannot reach
    /// the daemon, or a Cast device that has not been seen lately).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// GET /api/v1/zones - The stereo-zone sinks in use
pub async fn get_zones(State(state): State<AppState>) -> Json<ZonesBody> {
    let audio = state.engine.read().await.audio();
    let zones = audio.snapshot().zones;
    let mut warnings = crate::dlna::zone_warnings(&zones);
    warnings.extend(crate::cast::zone_warnings(&zones));
    Json(ZonesBody { zones, warnings })
}

/// POST /api/v1/zones - Replace the stereo-zone sinks
pub async fn set_zones(
    State(state): State<AppState>,
    Json(req): Json<ZonesBody>,
) -> Result<Json<ZonesBody>, ApiError> {
    hub(&state).await;
    let audio = state.engine.read().await.audio();
    let before = audio.snapshot().zones;
    let zones = req.zones.clone();
    run(move || audio.set_zones(zones)).await?;
    crate::cast::zones_added(&before, &req.zones);
    state
        .remember(move |cfg| {
            crate::dlna::remember_zones(cfg, &req.zones);
            crate::cast::remember_zones(cfg, &req.zones);
            cfg.zones = req.zones;
        })
        .await;
    Ok(get_zones(State(state)).await)
}

/// Close and open the zone `id`, which gives its sink a new buffering.
pub(crate) async fn reopen_zone(state: &AppState, id: &str) -> Result<(), ApiError> {
    let audio = state.engine.read().await.audio();
    let zones = audio.snapshot().zones;
    if !zones.iter().any(|z| z == id) {
        return Ok(());
    }
    let without: Vec<String> = zones.iter().filter(|z| *z != id).cloned().collect();
    run(move || {
        audio.set_zones(without)?;
        audio.set_zones(zones)
    })
    .await
}

async fn run(
    f: impl FnOnce() -> Result<(), crate::audio_engine::ControlError> + Send + 'static,
) -> Result<(), ApiError> {
    use crate::audio_engine::ControlError;
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e @ ControlError::Invalid(_))) => Err(error(StatusCode::BAD_REQUEST, e.to_string())),
        Ok(Err(e @ ControlError::Conflict(_))) => Err(error(StatusCode::CONFLICT, e.to_string())),
        Ok(Err(e @ ControlError::NotFound(_))) => Err(error(StatusCode::NOT_FOUND, e.to_string())),
        Err(e) => Err(error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct StreamQuery {
    #[serde(default)]
    pub t: String,
}

/// GET|HEAD /stream/{file} - The audio stream itself
pub async fn serve_stream(
    State(state): State<AppState>,
    Path(file): Path<String>,
    Query(q): Query<StreamQuery>,
    request: Request,
) -> Response {
    // Without connection info (in-process tests) the peer counts as local.
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0.ip());
    let hub = hub(&state).await;
    let (stream, format) = match hub.resolve(&file, &q.t, peer) {
        Ok(found) => found,
        Err(e) => {
            let code = match e {
                StreamError::Forbidden => StatusCode::FORBIDDEN,
                StreamError::NotFound | StreamError::BadFormat => StatusCode::NOT_FOUND,
            };
            return (code, e.to_string()).into_response();
        }
    };
    let dlna = request.headers().contains_key("transferMode.dlna.org");
    let head = request.method() == Method::HEAD;
    let content_type = format.content_type(stream.sample_rate(), http_stream::CHANNELS);
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCEPT_RANGES, "none");
    if dlna {
        builder = builder.header(
            "transferMode.dlna.org",
            HeaderValue::from_static("Streaming"),
        );
    }
    if head {
        return builder.body(Body::empty()).expect("response");
    }
    let sub = stream.subscribe(format);
    let body = futures_util::stream::unfold(sub, |mut sub| async move {
        sub.next_bytes()
            .await
            .map(|bytes| (Ok::<_, std::io::Error>(bytes), sub))
    });
    builder.body(Body::from_stream(body)).expect("response")
}

/// Make the saved streams (at start-up). Problems are returned as warnings.
pub async fn restore_streams(state: &AppState, streams: &[HttpStreamConfig]) -> Vec<String> {
    let hub = hub(state).await;
    let mut warnings = Vec::new();
    for s in streams {
        let id = format!("{}{}", http_stream::PREFIX, s.name);
        if hub.get(&id).is_some() {
            continue;
        }
        if let Err(e) = hub.add_stream(&s.name, s.buffer_ms) {
            warnings.push(format!("stored HTTP stream {} not made: {e}", s.name));
        }
    }
    warnings
}
