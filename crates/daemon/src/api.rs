// SPDX-License-Identifier: Apache-2.0

//! REST API handlers

use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    audio_engine::{ControlError, EngineSnapshot, PlayState, CALIBRATION_RUNS},
    calibrate::{CalibrationRequest, CalibrationStatus, StartError},
    engine::{SpeakerInfo, SpeakerStats},
    processing::ProcessingConfig,
    AppState,
};
use audio_ninja::calibration::SpeakerCorrection;
use audio_ninja::meter::DBFS_FLOOR;
use audio_ninja::router::Route;
use audio_ninja::sink::{probe_sink, SinkCodec};
use audio_ninja::system_audio::{self, SystemAudio};
use audio_ninja::{Position3, SpeakerDescriptor, SpeakerKind, SpeakerLayout, SpeakerRole};
use tracing::warn;

#[derive(Serialize)]
pub struct StatusResponse {
    status: String,
    version: String,
    uptime_secs: u64,
}

#[derive(Serialize)]
pub struct InfoResponse {
    name: String,
    version: String,
    features: Vec<String>,
}

/// `POST /layout` body. Either a `preset`, or `speakers` (optionally
/// `based_on` a preset, which `preset` also means when both are given).
#[derive(Deserialize)]
pub struct LayoutRequest {
    preset: Option<String>,
    pub(crate) name: Option<String>,
    based_on: Option<String>,
    speakers: Option<Vec<SpeakerRequest>>,
}

impl LayoutRequest {
    pub(crate) fn names_no_preset(&self) -> bool {
        self.preset.is_none() && self.based_on.is_none()
    }

    /// Neither a preset nor speakers: at most a name.
    pub(crate) fn names_no_layout(&self) -> bool {
        self.names_no_preset() && self.speakers.is_none()
    }
}

/// One speaker in a `POST /layout` body. `speaker_id` is the v0.1 spelling
/// of `id`. Without an azimuth, the label's nominal position is used.
#[derive(Deserialize)]
pub struct SpeakerRequest {
    id: Option<String>,
    speaker_id: Option<String>,
    name: Option<String>,
    label: Option<String>,
    kind: Option<SpeakerKind>,
    azimuth: Option<f32>,
    elevation: Option<f32>,
    distance: Option<f32>,
    max_spl_db: Option<f32>,
    /// Seconds, as `GET /layout` gives it.
    latency: Option<f64>,
}

/// A layout as the API returns it: the v2 speaker fields, plus the v0.1
/// `role` and Cartesian `position` for older clients.
#[derive(Serialize)]
pub struct LayoutView {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    based_on: Option<String>,
    speakers: Vec<SpeakerView>,
}

#[derive(Serialize)]
pub struct SpeakerView {
    #[serde(flatten)]
    speaker: SpeakerDescriptor,
    role: SpeakerRole,
    position: Position3,
}

impl From<&SpeakerLayout> for LayoutView {
    fn from(l: &SpeakerLayout) -> Self {
        Self {
            name: l.name.clone(),
            based_on: l.based_on.clone(),
            speakers: l.speakers.iter().map(SpeakerView::from).collect(),
        }
    }
}

impl From<&SpeakerDescriptor> for SpeakerView {
    fn from(s: &SpeakerDescriptor) -> Self {
        Self {
            role: s.role(),
            position: s.position(),
            speaker: s.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct ErrorResponse {
    pub(crate) error: String,
}

pub(crate) type ApiError = (StatusCode, Json<ErrorResponse>);

pub(crate) fn error_response(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(ErrorResponse { error: msg.into() }))
}

/// Map an engine refusal to a status code.
fn control_error(e: ControlError) -> ApiError {
    let code = match &e {
        ControlError::NotFound(_) => StatusCode::NOT_FOUND,
        ControlError::Invalid(_) => StatusCode::BAD_REQUEST,
        ControlError::Conflict(_) => StatusCode::CONFLICT,
    };
    error_response(code, e.to_string())
}

/// Run a blocking engine request off the async runtime.
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ControlError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(control_error)
}

/// Read the engine snapshot without holding the state lock afterwards.
async fn snapshot(state: &AppState) -> EngineSnapshot {
    state.engine.read().await.audio().snapshot()
}

/// GET /api/v1/status
pub async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    Json(StatusResponse {
        status: "running".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_secs: state.started_at.elapsed().as_secs(),
    })
}

/// GET /api/v1/info
pub async fn info() -> Json<InfoResponse> {
    Json(InfoResponse {
        name: "Audio Ninja Engine".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        features: vec![
            "IAMF".to_string(),
            "VBAP".to_string(),
            "HOA".to_string(),
            "RTP Transport".to_string(),
            "Room Calibration".to_string(),
        ],
    })
}

/// GET /api/v1/speakers
pub async fn list_speakers(State(state): State<AppState>) -> Json<Vec<SpeakerInfo>> {
    let engine = state.engine.read().await;
    let speakers: Vec<SpeakerInfo> = engine.speakers.values().cloned().collect();
    Json(speakers)
}

/// POST /api/v1/speakers/discover
///
/// Deprecated, does nothing: network speakers join by themselves and appear in
/// `GET /sinks`. Kept so that existing clients don't get an error.
pub async fn discover_speakers() -> StatusCode {
    StatusCode::ACCEPTED
}

/// GET /api/v1/speakers/:id
pub async fn get_speaker(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<SpeakerInfo>, StatusCode> {
    let engine = state.engine.read().await;
    engine
        .speakers
        .get(&id)
        .cloned()
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

/// DELETE /api/v1/speakers/:id
pub async fn remove_speaker(State(state): State<AppState>, Path(id): Path<Uuid>) -> StatusCode {
    let mut engine = state.engine.write().await;
    if engine.remove_speaker(&id).is_some() {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

/// GET /api/v1/layout
pub async fn get_layout(State(state): State<AppState>) -> Result<Json<LayoutView>, StatusCode> {
    let engine = state.engine.read().await;
    engine
        .layout
        .as_ref()
        .map(|l| Json(LayoutView::from(l)))
        .ok_or(StatusCode::NOT_FOUND)
}

/// Build the layout a `POST /layout` body asks for, checked.
pub(crate) fn layout_from_request(request: LayoutRequest) -> Result<SpeakerLayout, ApiError> {
    let bad = |msg: String| error_response(StatusCode::BAD_REQUEST, msg);
    let preset_layout = |name: &str| {
        SpeakerLayout::from_preset(name).ok_or_else(|| {
            bad(format!(
                "unknown preset {name:?}; known: {}",
                audio_ninja::presets::preset_names()
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    };
    let based_on = request.based_on.or(request.preset);
    let mut layout = match request.speakers {
        None => {
            let preset = based_on.ok_or_else(|| bad("give a preset or speakers".into()))?;
            preset_layout(&preset)?
        }
        Some(speakers) => {
            if let Some(p) = &based_on {
                preset_layout(p)?;
            }
            let speakers = speakers
                .into_iter()
                .map(speaker_from_request)
                .collect::<Result<Vec<_>, String>>()
                .map_err(bad)?;
            SpeakerLayout {
                name: based_on.clone().unwrap_or_else(|| "custom".into()),
                based_on,
                speakers,
            }
        }
    };
    if let Some(name) = request.name {
        layout.name = name;
    }
    check_layout_name(&layout.name)?;
    layout.validate().map_err(|e| bad(e.to_string()))?;
    Ok(layout)
}

pub(crate) fn check_layout_name(name: &str) -> Result<(), ApiError> {
    if name.trim().is_empty() || name.chars().count() > 64 {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "the layout name must be 1 to 64 characters",
        ));
    }
    Ok(())
}

fn speaker_from_request(sp: SpeakerRequest) -> Result<SpeakerDescriptor, String> {
    use audio_ninja::layout::{wrap_azimuth, Label, DEFAULT_DISTANCE_M, DEFAULT_MAX_SPL_DB};
    let id = sp.id.or(sp.speaker_id).ok_or("every speaker needs an id")?;
    let label = match sp.label.filter(|l| !l.trim().is_empty()) {
        Some(text) => Some(Label::parse(&text).ok_or_else(|| {
            format!("speaker {id}: {text:?} is not an ITU-R BS.2051 label (like M+030, U-045, T+000 or LFE1)")
        })?),
        None => None,
    };
    let (azimuth, elevation) = match (sp.azimuth, label) {
        (Some(az), _) => (wrap_azimuth(az), sp.elevation.unwrap_or(0.0)),
        (None, Some(l)) => {
            let (az, el) = l.nominal();
            (az, sp.elevation.unwrap_or(el))
        }
        (None, None) => return Err(format!("speaker {id} needs an azimuth or a label")),
    };
    let kind = sp.kind.unwrap_or(if label.is_some_and(Label::is_lfe) {
        SpeakerKind::Subwoofer
    } else {
        SpeakerKind::FullRange
    });
    let latency = std::time::Duration::try_from_secs_f64(sp.latency.unwrap_or(0.0))
        .map_err(|_| format!("speaker {id}: latency must be a positive number of seconds"))?;
    Ok(SpeakerDescriptor {
        name: sp.name.unwrap_or_else(|| id.clone()),
        id,
        label: label.map(|l| l.to_string()),
        kind,
        azimuth,
        elevation,
        distance: sp.distance.unwrap_or(DEFAULT_DISTANCE_M),
        max_spl_db: sp.max_spl_db.unwrap_or(DEFAULT_MAX_SPL_DB),
        latency,
    })
}

/// POST /api/v1/layout
///
/// Routes are keyed by speaker id, so they survive renames, moves and label
/// changes; routes for speakers no longer in the layout are dropped. The
/// layout is not a saved one (see [`crate::layouts`]), so none is active.
pub async fn set_layout(
    State(state): State<AppState>,
    Json(request): Json<LayoutRequest>,
) -> Result<Json<LayoutView>, ApiError> {
    let layout = layout_from_request(request)?;
    let _gate = state.layouts.gate.lock().await;
    if state.calibration.status().running {
        return Err(error_response(StatusCode::CONFLICT, CALIBRATION_RUNS));
    }
    let mut library = state.layouts.library();
    library.leave_active(crate::layouts::chosen_routes(&state).await);
    state.layouts.set(library.clone());
    let mut engine = state.engine.write().await;
    let audio = engine.audio();
    engine.set_layout(layout.clone());
    drop(engine);
    // Routes for removed speakers are dropped; the layout itself is accepted.
    let for_engine = layout.clone();
    if let Err((_, Json(e))) = blocking(move || audio.apply_layout(&for_engine)).await {
        warn!("engine did not take the new layout: {}", e.error);
    }
    let ids = layout.ids();
    let view = LayoutView::from(&layout);
    state
        .remember(move |cfg| {
            cfg.layout = Some(layout);
            // Same rule as the engine: routes to removed speakers go.
            cfg.routes.retain(|r| ids.contains(&r.speaker_id));
            library.store(cfg);
        })
        .await;
    state.events.nudge();
    Ok(Json(view))
}

/// POST /api/v1/transport/play
pub async fn transport_play(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    let audio = state.engine.read().await.audio();
    tokio::task::spawn_blocking(move || audio.play())
        .await
        .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| error_response(StatusCode::CONFLICT, e))?;
    state.events.nudge();
    Ok(StatusCode::OK)
}

/// POST /api/v1/transport/pause
pub async fn transport_pause(State(state): State<AppState>) -> StatusCode {
    state.engine.read().await.audio().pause();
    state.events.nudge();
    StatusCode::OK
}

/// POST /api/v1/transport/stop
pub async fn transport_stop(State(state): State<AppState>) -> StatusCode {
    state.engine.read().await.audio().stop();
    state.events.nudge();
    StatusCode::OK
}

/// GET /api/v1/transport/status
pub async fn transport_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    let snap = snapshot(&state).await;
    Json(serde_json::json!({
        "state": snap.state,
        "file": snap.file.as_ref().map(|p| p.to_string_lossy()),
        "live": snap.live.as_ref().map(|l| &l.device),
    }))
}

/// POST /api/v1/calibration/start - Measure the speakers with a microphone
pub async fn calibration_start(
    State(state): State<AppState>,
    body: Option<Json<CalibrationRequest>>,
) -> Result<(StatusCode, Json<CalibrationStatus>), ApiError> {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    // The layout must not change between reading it and the start.
    let _gate = state.layouts.gate.lock().await;
    let (audio, layout) = {
        let engine = state.engine.read().await;
        (engine.audio(), engine.layout.clone())
    };
    let snap = audio.snapshot();
    if snap.layout_speakers.is_empty() {
        return Err(error_response(
            StatusCode::CONFLICT,
            "set a speaker layout before calibrating",
        ));
    }
    if snap.state == PlayState::Playing {
        return Err(error_response(
            StatusCode::CONFLICT,
            "pause or stop playback before calibrating",
        ));
    }
    let ids = req
        .speakers
        .clone()
        .unwrap_or_else(|| snap.layout_speakers.clone());
    let mut speakers: Vec<(String, bool)> = Vec::with_capacity(ids.len());
    for id in ids {
        if !snap.layout_speakers.contains(&id) {
            return Err(error_response(
                StatusCode::BAD_REQUEST,
                format!("speaker {id} is not in the layout"),
            ));
        }
        if speakers.iter().any(|(s, _)| *s == id) {
            return Err(error_response(
                StatusCode::BAD_REQUEST,
                format!("speaker {id} is listed twice"),
            ));
        }
        let is_lfe = layout
            .as_ref()
            .and_then(|l| l.by_id(&id))
            .map_or_else(|| id.eq_ignore_ascii_case("lfe"), |s| s.is_subwoofer());
        speakers.push((id, is_lfe));
    }
    match state.calibration.start(audio, speakers, req) {
        Ok(()) => Ok((StatusCode::ACCEPTED, Json(state.calibration.status()))),
        Err(StartError::Busy) => Err(error_response(
            StatusCode::CONFLICT,
            "a calibration is already running",
        )),
        Err(StartError::Invalid(e)) => Err(error_response(StatusCode::BAD_REQUEST, e)),
    }
}

/// GET /api/v1/calibration/status
pub async fn calibration_status(State(state): State<AppState>) -> Json<CalibrationStatus> {
    Json(state.calibration.status())
}

/// POST /api/v1/calibration/cancel
pub async fn calibration_cancel(
    State(state): State<AppState>,
) -> Result<Json<CalibrationStatus>, ApiError> {
    if !state.calibration.cancel() {
        return Err(error_response(
            StatusCode::CONFLICT,
            "no calibration is running",
        ));
    }
    Ok(Json(state.calibration.status()))
}

/// The routes with the last calibration's corrections written in. With
/// auto routing, each speaker of `room` (the layout) is first wired to the
/// channel of the output it plays on, now or once that opens; those without one
/// get no route. Blocks.
fn corrected_routes(
    snap: &EngineSnapshot,
    room: &[SpeakerDescriptor],
    results: &[SpeakerCorrection],
) -> Result<Vec<Route>, ApiError> {
    let mut routes = snap.routes.clone();
    if routes.is_empty() {
        let (sink_id, channels) = match snap.sinks.iter().find(|s| s.master) {
            Some(m) => (m.id.clone(), snap.auto_channels.clone()),
            None => {
                let id = snap.default_sink.clone().ok_or_else(|| {
                    error_response(StatusCode::CONFLICT, "no output to route the speakers to")
                })?;
                let sink = probe_sink(&id)
                    .map_err(|e| error_response(StatusCode::CONFLICT, e.to_string()))?;
                let channels = sink.auto_channels(room, sink.channels_for(room.len()));
                (id, channels)
            }
        };
        routes = room
            .iter()
            .zip(channels)
            .filter_map(|(speaker, channel)| {
                Some(Route {
                    speaker_id: speaker.id.clone(),
                    sink_id: sink_id.clone(),
                    channel: channel?,
                    trim_db: 0.0,
                    delay_ms: 0.0,
                    peq: Vec::new(),
                })
            })
            .collect();
    }
    let mut unrouted = Vec::new();
    for c in results {
        match routes.iter_mut().find(|r| r.speaker_id == c.speaker_id) {
            Some(r) => {
                r.trim_db = c.trim_db;
                r.delay_ms = c.delay_ms;
                r.peq = c.peq.clone();
            }
            None => unrouted.push(c.speaker_id.clone()),
        }
    }
    if !unrouted.is_empty() {
        return Err(error_response(
            StatusCode::CONFLICT,
            format!("no route for {}; route them first", unrouted.join(", ")),
        ));
    }
    Ok(routes)
}

async fn blocking_routes(
    snap: EngineSnapshot,
    room: Vec<SpeakerDescriptor>,
    results: Vec<SpeakerCorrection>,
) -> Result<Vec<Route>, ApiError> {
    tokio::task::spawn_blocking(move || corrected_routes(&snap, &room, &results))
        .await
        .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
}

/// What plays now, and the layout's speakers.
async fn snapshot_and_room(state: &AppState) -> (EngineSnapshot, Vec<SpeakerDescriptor>) {
    let engine = state.engine.read().await;
    let room = engine.layout.as_ref().map(|l| l.speakers.clone());
    (engine.audio().snapshot(), room.unwrap_or_default())
}

fn finished_calibration(state: &AppState) -> Result<Vec<SpeakerCorrection>, ApiError> {
    state.calibration.results().ok_or_else(|| {
        error_response(
            StatusCode::CONFLICT,
            "no finished calibration; run one first",
        )
    })
}

/// POST /api/v1/calibration/apply - Write the corrections into the routes
pub async fn calibration_apply(
    State(state): State<AppState>,
) -> Result<Json<RoutingView>, ApiError> {
    let results = finished_calibration(&state)?;
    let (snap, room) = snapshot_and_room(&state).await;
    let routes = blocking_routes(snap, room, results).await?;
    let audio = state.engine.read().await.audio();
    let to_set = routes.clone();
    blocking(move || audio.set_routing(to_set)).await?;
    state.remember(move |cfg| cfg.routes = routes).await;
    state.calibration.mark_applied();
    Ok(get_routing(State(state)).await)
}

#[derive(Deserialize)]
pub struct ExportQuery {
    sink: Option<String>,
}

/// GET /api/v1/calibration/export - The corrections as a CamillaDSP config
///
/// Covers one sink's channels: `sink`, or the one most measured speakers
/// play on.
pub async fn calibration_export(
    State(state): State<AppState>,
    Query(q): Query<ExportQuery>,
) -> Result<([(header::HeaderName, &'static str); 1], String), ApiError> {
    let results = finished_calibration(&state)?;
    let (snap, room) = snapshot_and_room(&state).await;
    let routes = blocking_routes(snap.clone(), room, results.clone()).await?;
    let sink = match q.sink {
        Some(s) => s,
        None => {
            let measured = |sink: &str| {
                results
                    .iter()
                    .filter(|c| {
                        routes
                            .iter()
                            .any(|r| r.speaker_id == c.speaker_id && r.sink_id == sink)
                    })
                    .count()
            };
            routes
                .iter()
                .map(|r| r.sink_id.clone())
                .max_by_key(|s| measured(s))
                .ok_or_else(|| error_response(StatusCode::CONFLICT, "no routes to export"))?
        }
    };
    let on_sink: Vec<Route> = routes.into_iter().filter(|r| r.sink_id == sink).collect();
    if on_sink.is_empty() {
        return Err(error_response(
            StatusCode::NOT_FOUND,
            format!("no speaker is routed to {sink}"),
        ));
    }
    let channels = snap
        .sinks
        .iter()
        .find(|s| s.id == sink)
        .map(|s| s.channels)
        .unwrap_or(0)
        .max(on_sink.iter().map(|r| r.channel + 1).max().unwrap_or(0));
    let rate = state.calibration.status().sample_rate.unwrap_or(48_000);
    let yaml = audio_ninja::dspconfig::routes_to_camilladsp(&on_sink, &sink, channels, rate);
    Ok(([(header::CONTENT_TYPE, "application/yaml")], yaml))
}

/// GET /api/v1/stats
pub async fn stats(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.engine.read().await;
    let snap = engine.audio().snapshot();
    let total_speakers = engine.speakers.len();
    let online_speakers = engine.speakers.values().filter(|s| s.online).count();

    Json(serde_json::json!({
        "total_speakers": total_speakers,
        "online_speakers": online_speakers,
        "transport_state": snap.state,
        "has_layout": engine.layout.is_some(),
    }))
}

/// GET /api/v1/stats/network - Network bandwidth statistics
pub async fn stats_network(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.engine.read().await;
    let snap = engine.audio().snapshot();
    let active_speakers = engine.speakers.values().filter(|s| s.online).count();
    let sample_rate = snap.media.as_ref().map(|m| m.sample_rate).unwrap_or(48000);
    // Estimate bandwidth based on active speakers and sample rate
    let base_kbps = if snap.state == PlayState::Playing {
        (sample_rate as f64 * 2.0 * 16.0 / 8.0 / 1000.0) * active_speakers.max(1) as f64
    } else {
        0.0
    };
    Json(serde_json::json!({
        "sent_kbps": base_kbps,
        "received_kbps": base_kbps * 0.01,
        "peak_sent_kbps": base_kbps * 1.2,
        "peak_received_kbps": base_kbps * 0.015,
        "packets_sent": 0u64,
        "packets_received": 0u64,
    }))
}

/// GET /api/v1/stats/latency - Latency statistics across speakers
pub async fn stats_latency(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.engine.read().await;
    let snap = engine.audio().snapshot();

    // Network speakers' reported latencies (none until network sinks exist).
    let latencies: Vec<f64> = engine
        .speaker_stats
        .values()
        .map(|s| s.latency_ms as f64)
        .collect();
    let (min, max, mean, stddev) = if latencies.is_empty() {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        let min = latencies.iter().cloned().fold(f64::INFINITY, f64::min);
        let max = latencies.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let mean = latencies.iter().sum::<f64>() / latencies.len() as f64;
        let variance =
            latencies.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / latencies.len() as f64;
        (min, max, mean, variance.sqrt())
    };

    let output_ms = snap
        .sinks
        .iter()
        .find(|s| s.master)
        .map(|s| s.total_latency_ms);
    Json(serde_json::json!({
        "min_ms": min,
        "max_ms": max,
        "mean_ms": mean,
        "stddev_ms": stddev,
        "samples": latencies,
        "speaker_count": engine.speakers.len(),
        "output_latency_ms": output_ms,
        "timeline_error_ms": snap.timeline_error_ms,
        "sinks": snap.sinks.iter().map(|s| serde_json::json!({
            "id": s.id,
            "master": s.master,
            "total_ms": s.total_latency_ms,
            "stages": s.latency,
        })).collect::<Vec<_>>(),
    }))
}

/// GET /api/v1/stats/daemon - Daemon process statistics
pub async fn stats_daemon(State(state): State<AppState>) -> Json<serde_json::Value> {
    let uptime = state.started_at.elapsed().as_secs();

    // Read process stats from /proc/self (Linux)
    let (cpu_percent, memory_mb) = read_proc_stats();

    Json(serde_json::json!({
        "cpu_percent": cpu_percent,
        "memory_mb": memory_mb,
        "uptime_secs": uptime,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Read process stats from /proc/self on Linux, fallback to zeros.
fn read_proc_stats() -> (f64, f64) {
    #[cfg(target_os = "linux")]
    {
        use std::sync::Mutex;

        // Track previous CPU tick values to compute delta-based CPU usage
        static PREV: Mutex<Option<(u64, std::time::Instant)>> = Mutex::new(None);

        let memory_mb = std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|s| {
                s.split_whitespace()
                    .nth(1)
                    .and_then(|r| r.parse::<f64>().ok())
            })
            .map(|rss_pages| rss_pages * 4096.0 / (1024.0 * 1024.0))
            .unwrap_or(0.0);

        // CPU: read total process ticks from /proc/self/stat (fields 14+15 = utime+stime)
        let cpu_percent = std::fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|stat| {
                // Fields after the (comm) block are space-separated; utime=field[13], stime=field[14]
                let after_paren = stat.rfind(')')?.checked_add(2)?;
                let fields: Vec<&str> = stat[after_paren..].split_whitespace().collect();
                let utime: u64 = fields.get(11)?.parse().ok()?;
                let stime: u64 = fields.get(12)?.parse().ok()?;
                let total_ticks = utime + stime;

                let mut prev = PREV.lock().ok()?;
                let ticks_per_sec = 100.0; // sysconf(_SC_CLK_TCK) is usually 100 on Linux

                let pct = if let Some((prev_ticks, prev_time)) = prev.as_ref() {
                    let dt = prev_time.elapsed().as_secs_f64();
                    if dt > 0.01 {
                        let dticks = total_ticks.saturating_sub(*prev_ticks) as f64;
                        (dticks / ticks_per_sec / dt * 100.0).min(100.0 * num_cpus())
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };

                *prev = Some((total_ticks, std::time::Instant::now()));
                Some(pct)
            })
            .unwrap_or(0.0);

        (cpu_percent, memory_mb)
    }
    #[cfg(not(target_os = "linux"))]
    {
        (0.0, 0.0)
    }
}

/// Return number of logical CPUs (for CPU% normalization)
#[cfg(target_os = "linux")]
fn num_cpus() -> f64 {
    std::thread::available_parallelism()
        .map(|n| n.get() as f64)
        .unwrap_or(1.0)
}

/// GET /api/v1/stats/sync - Speaker synchronization statistics
pub async fn stats_sync(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.engine.read().await;
    let speakers: Vec<serde_json::Value> = engine
        .speakers
        .iter()
        .map(|(id, info)| {
            let stats = engine.speaker_stats.get(id);
            serde_json::json!({
                "id": id.to_string(),
                "name": info.name,
                "sync_error_ms": stats.map(|s| s.jitter_ms).unwrap_or(0.0),
                "status": if stats.map(|s| s.jitter_ms < 5.0).unwrap_or(true) {
                    "locked"
                } else if stats.map(|s| s.jitter_ms < 20.0).unwrap_or(false) {
                    "drift"
                } else {
                    "unlocked"
                },
            })
        })
        .collect();

    Json(serde_json::json!({
        "speakers": speakers,
        "overall_status": if speakers.is_empty() { "no_speakers" }
            else if speakers.iter().all(|s| s["status"] == "locked") { "locked" }
            else { "drift" },
    }))
}

/// GET /api/v1/aes67 - The AES67 stream and its PTP clock, or
/// `enabled: false` when the daemon was started without `--aes67-dest`.
pub async fn aes67_status() -> Json<serde_json::Value> {
    let Some(stream) = audio_ninja::sink::aes67::installed() else {
        return Json(serde_json::json!({ "enabled": false }));
    };
    let c = stream.config();
    Json(serde_json::json!({
        "enabled": true,
        "name": c.name,
        "destination": c.dest.to_string(),
        "source": stream.source().to_string(),
        "channels": c.channels,
        "latency_ms": c.latency_ns as f64 / 1e6,
        "in_use": stream.in_use(),
        "ptp": stream.ptp().status(),
        "sdp": stream.current_sdp(),
    }))
}

/// GET /api/v1/stats/audio-levels - Real-time audio levels from the engine
///
/// The `*_db_*` and `per_speaker_db` values are peak dBFS; `channels` also
/// carries RMS. Silence and "nothing playing" read -120 dBFS.
pub async fn stats_audio_levels(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(audio_levels_view(&snapshot(&state).await))
}

/// The body of `GET /stats/audio-levels`; also the `meters` event.
pub fn audio_levels_view(snap: &EngineSnapshot) -> serde_json::Value {
    let peak = |levels: &[audio_ninja::meter::ChannelLevels], i: usize| -> f32 {
        levels
            .get(i)
            .or_else(|| levels.first())
            .map(|l| l.peak_db)
            .unwrap_or(DBFS_FLOOR)
    };
    // Per speaker once a layout is set; per output channel before that.
    let per_speaker_db: Vec<f32> = if snap.speaker_levels.is_empty() {
        snap.output_levels.iter().map(|l| l.peak_db).collect()
    } else {
        snap.speaker_levels
            .iter()
            .map(|l| l.levels.peak_db)
            .collect()
    };

    serde_json::json!({
        "input_db_left": peak(&snap.input_levels, 0),
        "input_db_right": peak(&snap.input_levels, 1),
        "output_db_left": peak(&snap.output_levels, 0),
        "output_db_right": peak(&snap.output_levels, 1),
        "per_speaker_db": per_speaker_db,
        "speakers": snap.speaker_levels,
        "channels": snap.output_levels,
        "input_channels": snap.input_levels,
        "clipping": snap.clipped,
        "source": "engine",
    })
}

/// GET /api/v1/speakers/:id/stats
pub async fn speaker_stats(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<SpeakerStats>, StatusCode> {
    let engine = state.engine.read().await;
    engine
        .speaker_stats
        .get(&id)
        .cloned()
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}
// ===== Audio Input/Output Endpoints =====

#[derive(Serialize)]
pub struct InputDeviceInfo {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub max_channels: u32,
    pub available: bool,
}

#[derive(Serialize)]
pub struct OutputDeviceInfo {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub max_channels: u32,
    pub available: bool,
    pub is_default: bool,
}

#[derive(Deserialize)]
pub struct LoadFileRequest {
    pub file_path: String,
    /// IAMF: the mix presentation to play instead of the best fit.
    #[serde(default)]
    pub mix_presentation_id: Option<u32>,
}

#[derive(Deserialize, Default)]
pub struct LoadInputRequest {
    /// An id from `GET /input/devices` or a device name, or `system` for
    /// what the computer plays; otherwise the source chosen with
    /// `POST /input/select`, else the default input.
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub sample_rate: Option<u32>,
}

/// Rates tried for a live input when none is asked for.
const LIVE_RATES: [u32; 2] = [48_000, 44_100];
/// More of them for what the computer plays: Windows captures an output only at
/// the rate it runs at.
const SYSTEM_RATES: [u32; 5] = [48_000, 44_100, 96_000, 192_000, 88_200];

/// Latency a live input keeps, before the sinks' own.
const LIVE_TARGET_MS: u32 = 30;

#[derive(Deserialize)]
pub struct SelectInputRequest {
    pub source_id: String,
}

#[derive(Deserialize)]
pub struct SelectOutputRequest {
    pub device_id: String,
}

#[derive(Deserialize)]
pub struct SetTransportModeRequest {
    pub mode: String, // "file", "stream", or "mixed"
}

#[derive(Deserialize)]
pub struct SeekRequest {
    pub position: u64,
}

/// GET /api/v1/input/devices - List all input devices
pub async fn list_input_devices(State(state): State<AppState>) -> Json<Vec<InputDeviceInfo>> {
    let mut engine = state.engine.write().await;
    if let Ok(devices) = engine.enumerate_input_devices() {
        let system = engine.input_manager.get_loopback_devices();
        let system = system.iter().any(|d| d.available);
        let infos: Vec<InputDeviceInfo> = devices
            .iter()
            .map(|d| {
                let parts: Vec<&str> = d.split(" (").collect();
                let is_system = parts[0] == system_audio::DEVICE_NAME;
                InputDeviceInfo {
                    id: d.clone(),
                    name: parts.first().map(|s| s.to_string()).unwrap_or_default(),
                    device_type: parts
                        .get(1)
                        .map(|s| s.trim_end_matches(')').to_string())
                        .unwrap_or_default(),
                    max_channels: 2,
                    available: !is_system || system,
                }
            })
            .collect();
        Json(infos)
    } else {
        Json(vec![])
    }
}

/// GET /api/v1/output/devices - List all output devices
pub async fn list_output_devices(State(state): State<AppState>) -> Json<Vec<OutputDeviceInfo>> {
    let mut engine = state.engine.write().await;
    if let Ok(devices) = engine.enumerate_output_devices() {
        let infos: Vec<OutputDeviceInfo> = devices
            .iter()
            .enumerate()
            .map(|(idx, d)| {
                let parts: Vec<&str> = d.split(" (").collect();
                OutputDeviceInfo {
                    id: format!("output_{}", idx),
                    name: parts.first().map(|s| s.to_string()).unwrap_or_default(),
                    device_type: parts
                        .get(1)
                        .map(|s| s.trim_end_matches(')').to_string())
                        .unwrap_or_default(),
                    max_channels: 2,
                    available: true,
                    is_default: idx == 0,
                }
            })
            .collect();
        Json(infos)
    } else {
        Json(vec![])
    }
}

/// POST /api/v1/input/select - Select input source
pub async fn select_input_source(
    State(state): State<AppState>,
    Json(req): Json<SelectInputRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let mut engine = state.engine.write().await;
    match engine.select_input_source(&req.source_id) {
        Ok(source) => Ok(Json(serde_json::json!({
            "success": true,
            "source": source.source_type(),
            "device": source.device_name(),
        }))),
        Err(_) => Err(StatusCode::NOT_FOUND),
    }
}

/// POST /api/v1/output/select - Select output device
pub async fn select_output_device(
    State(state): State<AppState>,
    Json(req): Json<SelectOutputRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let mut engine = state.engine.write().await;
    let device = engine
        .select_output_device(&req.device_id)
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let audio = engine.audio();
    drop(engine);

    // Auto routing follows the selected device when it is a real sink.
    let sink_id = format!("cpal:{}", device.name);
    let chosen = sink_id.clone();
    let switched = blocking(move || audio.set_default_sink(chosen)).await;
    match &switched {
        Ok(()) => {
            state
                .remember(move |cfg| cfg.default_sink = Some(sink_id))
                .await
        }
        Err((_, Json(e))) => warn!("selected output {} is not usable: {}", device.name, e.error),
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "device": device.name,
        "device_type": device.device_type.to_string(),
        "channels": device.max_channels,
        "engine_output": switched.is_ok(),
    })))
}

/// POST /api/v1/transport/load-file - Load audio file for playback
pub async fn load_audio_file(
    State(state): State<AppState>,
    Json(req): Json<LoadFileRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let audio = state.engine.read().await.audio();
    let path = req.file_path.clone();
    let mix = req.mix_presentation_id;
    let info =
        tokio::task::spawn_blocking(move || crate::engine::load_audio_file(&audio, &path, mix))
            .await
            .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
            .map_err(|e| {
                warn!("failed to load {}: {}", req.file_path, e);
                error_response(StatusCode::BAD_REQUEST, e)
            })?;
    // The mode follows what is loaded.
    state
        .engine
        .write()
        .await
        .set_transport_mode(crate::engine::TransportMode::FilePlayback);

    Ok(Json(serde_json::json!({
        "success": true,
        "file": req.file_path,
        "status": "loaded",
        "sample_rate": info.sample_rate,
        "channels": info.channels,
        "channel_labels": info.channel_labels,
        "total_frames": info.total_frames,
        "codec": info.codec,
        "iamf": info.iamf,
    })))
}

/// POST /api/v1/transport/load-input - Play a live input (line in, or system
/// audio through a loopback or monitor device) instead of a file
pub async fn load_live_input(
    State(state): State<AppState>,
    body: Option<Json<LoadInputRequest>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    let (audio, selected) = {
        let engine = state.engine.read().await;
        let selected = engine
            .active_input_source()
            .map(|s| s.device_name().to_string());
        (engine.audio(), selected)
    };
    let device = req.device.or(selected);
    let rates: Vec<u32> = match req.sample_rate {
        Some(r) => vec![r],
        None if device.as_deref().is_some_and(system_audio::is_system) => SYSTEM_RATES.to_vec(),
        None => LIVE_RATES.to_vec(),
    };
    let result = tokio::task::spawn_blocking(move || {
        let mut last = String::new();
        for rate in rates {
            match audio_ninja::input::open_live_input(device.as_deref(), rate, LIVE_TARGET_MS) {
                Ok(input) => return audio.load_live(input),
                Err(e) => last = e.to_string(),
            }
        }
        Err(last)
    })
    .await
    .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let media = result.map_err(|e| {
        warn!("live input failed: {e}");
        error_response(StatusCode::BAD_REQUEST, e)
    })?;
    let snap = {
        let mut engine = state.engine.write().await;
        engine.set_transport_mode(crate::engine::TransportMode::LiveStream);
        engine.audio().snapshot()
    };
    Ok(Json(serde_json::json!({
        "success": true,
        "status": "loaded",
        "device": snap.live.map(|l| l.device),
        "sample_rate": media.sample_rate,
        "channels": media.channels,
        "latency_ms": LIVE_TARGET_MS,
    })))
}

/// POST /api/v1/transport/mode - Set transport mode (file/stream/mixed)
pub async fn set_transport_mode(
    State(state): State<AppState>,
    Json(req): Json<SetTransportModeRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    use crate::engine::TransportMode;

    let mode = match req.mode.to_lowercase().as_str() {
        "file" => TransportMode::FilePlayback,
        "stream" => TransportMode::LiveStream,
        "mixed" => TransportMode::Mixed,
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let mut engine = state.engine.write().await;
    engine.set_transport_mode(mode.clone());

    Ok(Json(serde_json::json!({
        "success": true,
        "mode": format!("{:?}", mode),
    })))
}

/// GET /api/v1/input/system - Whether what the computer plays can be captured,
/// and what the user has to do for it
pub async fn system_audio_status() -> Result<Json<SystemAudio>, ApiError> {
    tokio::task::spawn_blocking(system_audio::status)
        .await
        .map(Json)
        .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// GET /api/v1/input/status - Get current input status
pub async fn input_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.engine.read().await;
    if let Some(source) = engine.active_input_source() {
        Json(serde_json::json!({
            "active": true,
            "source_type": source.source_type(),
            "device": source.device_name(),
        }))
    } else {
        Json(serde_json::json!({
            "active": false,
            "source_type": null,
            "device": null,
        }))
    }
}

/// GET /api/v1/output/status - Get current output status
pub async fn output_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.engine.read().await;
    if let Some(device) = engine.active_output_device() {
        Json(serde_json::json!({
            "active": true,
            "device": device.name,
            "device_type": device.device_type.to_string(),
            "channels": device.max_channels,
        }))
    } else {
        Json(serde_json::json!({
            "active": false,
            "device": null,
            "device_type": null,
            "channels": 0,
        }))
    }
}

/// POST /api/v1/transport/seek - Seek to a frame position in the loaded file
pub async fn transport_seek(
    State(state): State<AppState>,
    Json(req): Json<SeekRequest>,
) -> StatusCode {
    let audio = state.engine.read().await.audio();
    if audio.snapshot().file.is_none() {
        return StatusCode::BAD_REQUEST;
    }
    audio.seek(req.position);
    state.events.nudge();
    StatusCode::OK
}

/// GET /api/v1/transport/playback-status - Get playback status
///
/// `position` and `total_samples` are in frames.
pub async fn playback_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.engine.read().await;
    let snap = engine.audio().snapshot();
    Json(playback_status_view(&engine.transport_mode, &snap))
}

/// The body of `GET /transport/playback-status`; also the `transport` event.
pub fn playback_status_view(
    mode: &crate::engine::TransportMode,
    snap: &EngineSnapshot,
) -> serde_json::Value {
    let media = snap.media.as_ref();
    serde_json::json!({
        "mode": format!("{:?}", mode),
        "file": snap.file.as_ref().map(|p| p.to_string_lossy()),
        "live": snap.live,
        "stream": snap.stream,
        "position": snap.position,
        "total_samples": media.and_then(|m| m.total_frames).unwrap_or(0),
        "sample_rate": media.map(|m| m.sample_rate).unwrap_or(48000),
        "channels": media.map(|m| m.channels).unwrap_or(0),
        "iamf": media.and_then(|m| m.iamf.as_ref()),
        "transport_state": snap.state,
        "underruns": snap.underruns,
        "output": snap.output_name,
        "timeline_error_ms": snap.timeline_error_ms,
        "last_error": snap.last_error,
    })
}

/// GET /api/v1/processing - Current processing settings
pub async fn get_processing(State(state): State<AppState>) -> Json<ProcessingConfig> {
    Json(snapshot(&state).await.processing)
}

/// POST /api/v1/processing - Replace processing settings (omitted fields take defaults)
pub async fn set_processing(
    State(state): State<AppState>,
    Json(cfg): Json<ProcessingConfig>,
) -> Result<Json<ProcessingConfig>, ApiError> {
    cfg.validate()
        .map_err(|e| error_response(StatusCode::BAD_REQUEST, e))?;
    state
        .engine
        .read()
        .await
        .audio()
        .set_processing(cfg.clone());
    let stored = cfg.clone();
    state.remember(move |c| c.processing = stored).await;
    Ok(Json(cfg))
}

/// GET /api/v1/config - The stored setup, where it is kept, and any problems
pub async fn get_config(State(state): State<AppState>) -> Json<serde_json::Value> {
    match state.config_view() {
        Some(view) => Json(serde_json::to_value(view).unwrap_or_default()),
        None => Json(serde_json::json!({
            "path": null,
            "persistent": false,
            "config": null,
            "warnings": [],
        })),
    }
}

// ===== Sinks & routing =====

#[derive(Deserialize)]
pub struct DefaultSinkRequest {
    pub sink_id: String,
}

#[derive(Deserialize)]
pub struct RoutingRequest {
    pub routes: Vec<Route>,
}

#[derive(Deserialize)]
pub struct TestToneRequest {
    pub speaker_id: Option<String>,
}

/// GET /api/v1/sinks - Sinks that can be opened, the default, and the open ones
pub async fn list_sinks(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let sinks = blocking(|| Ok(audio_ninja::sink::list_sinks())).await?;
    let snap = snapshot(&state).await;
    Ok(Json(serde_json::json!({
        "sinks": sinks,
        "default_sink": snap.default_sink,
        "active": snap.sinks,
        "added_delay_ms": snap.added_delay_ms,
        "listeners": snap.listeners,
    })))
}

/// GET /api/v1/sinks/active - The open sinks with their counters, without
/// looking for devices as `GET /sinks` does: cheap enough to read often
pub async fn active_sinks(State(state): State<AppState>) -> Json<serde_json::Value> {
    let snap = snapshot(&state).await;
    Json(serde_json::json!({
        "active": snap.sinks,
        "added_delay_ms": snap.added_delay_ms,
        "listeners": snap.listeners,
    }))
}

/// POST /api/v1/sinks/default - Choose the sink auto routing plays to
pub async fn set_default_sink(
    State(state): State<AppState>,
    Json(req): Json<DefaultSinkRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let audio = state.engine.read().await.audio();
    let id = req.sink_id.clone();
    blocking(move || audio.set_default_sink(id)).await?;
    let stored = req.sink_id.clone();
    state
        .remember(move |cfg| cfg.default_sink = Some(stored))
        .await;
    Ok(Json(serde_json::json!({ "default_sink": req.sink_id })))
}

#[derive(Deserialize)]
pub struct SinkCodecRequest {
    pub sink_id: String,
    /// `pcm`, `flac` or `opus`.
    pub codec: String,
}

/// POST /api/v1/sinks/codec - Choose what a network speaker or Snapcast
/// client is sent
pub async fn set_sink_codec(
    State(state): State<AppState>,
    Json(req): Json<SinkCodecRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let codec = SinkCodec::from_name(&req.codec).ok_or_else(|| {
        error_response(
            StatusCode::BAD_REQUEST,
            format!("codec is pcm, flac or opus; got {:?}", req.codec),
        )
    })?;
    let id = req.sink_id.clone();
    let status = blocking(move || Ok(audio_ninja::sink::set_codec(&id, codec)?)).await?;
    let id = req.sink_id.clone();
    state
        .remember(move |cfg| cfg.set_sink_codec(&id, codec))
        .await;
    Ok(Json(
        serde_json::json!({ "sink_id": req.sink_id, "codec": status }),
    ))
}

/// GET /api/v1/routing - Speaker wiring
pub async fn get_routing(State(state): State<AppState>) -> Json<RoutingView> {
    let snap = snapshot(&state).await;
    // Typed, not `json!`: a `Value` widens f32 trims to 17 digits.
    Json(RoutingView {
        mode: snap.routing_mode(),
        routes: snap.routes,
        speakers: snap.layout_speakers,
        default_sink: snap.default_sink,
    })
}

#[derive(Serialize)]
pub struct RoutingView {
    mode: &'static str,
    routes: Vec<Route>,
    speakers: Vec<String>,
    default_sink: Option<String>,
}

/// POST /api/v1/routing - Replace the speaker wiring (empty = auto)
pub async fn set_routing(
    State(state): State<AppState>,
    Json(req): Json<RoutingRequest>,
) -> Result<Json<RoutingView>, ApiError> {
    let audio = state.engine.read().await.audio();
    // A headphone listener or stereo zone is not a room speaker. One that was
    // wired before it asked for a mix keeps its route for when it stops.
    let wired = audio.snapshot().routes;
    let mix = audio_ninja::sink::rtp::installed().and_then(|server| {
        req.routes.iter().find(|r| {
            let id = r.sink_id.strip_prefix(audio_ninja::sink::rtp::PREFIX);
            let asks = id.and_then(|id| server.request(id));
            asks.is_some_and(|a| a.mode.is_mix()) && !wired.iter().any(|w| w.sink_id == r.sink_id)
        })
    });
    if let Some(r) = mix {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            format!(
                "{} asked for a mix of the whole layout, so it cannot be {}: start it without \
                 --mode first",
                r.sink_id, r.speaker_id
            ),
        ));
    }
    let routes = req.routes.clone();
    blocking(move || audio.set_routing(routes)).await?;
    state.remember(move |cfg| cfg.routes = req.routes).await;
    Ok(get_routing(State(state)).await)
}

/// POST /api/v1/routing/test-tone - Tone on one speaker; null stops it
pub async fn test_tone(
    State(state): State<AppState>,
    Json(req): Json<TestToneRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let audio = state.engine.read().await.audio();
    let speaker = req.speaker_id.clone();
    blocking(move || audio.test_tone(speaker)).await?;
    Ok(Json(serde_json::json!({ "test_tone": req.speaker_id })))
}
