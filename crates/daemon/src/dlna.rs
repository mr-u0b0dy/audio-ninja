// SPDX-License-Identifier: Apache-2.0

//! DLNA / UPnP renderers (Sonos included) as stereo zones.
//!
//! Renderers found on the network are `dlna:<udn>` sinks in `GET /sinks`.
//! Putting one in the zones (`POST /api/v1/zones`) points it at its own
//! HTTP stream and starts it.
//!
//! - `GET /api/v1/dlna`: the renderers and whether devices on the network
//!   can reach the daemon.
//! - `POST /api/v1/dlna/search`: search now and list what answered.
//! - `GET /api/v1/dlna/{udn}`, `POST /api/v1/dlna/{udn}`: one renderer;
//!   set its buffering (`buffer_ms`, the delay the user tunes) and format.
//! - `GET|POST /api/v1/dlna/{udn}/volume`: its volume, 0-100.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use audio_ninja::sink::dlna::{self, DlnaServer, RendererSettings, RendererStatus};
use audio_ninja::sink::http_stream::StreamFormat;

use crate::persist::{DaemonConfig, DlnaRendererConfig};
use crate::{streams, AppState};

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

/// Install the process's DLNA server, searching at `search_target`
/// (normally the SSDP multicast group). `network_reachable`: the API
/// listens beyond loopback, so renderers can fetch streams.
pub async fn install(
    state: &AppState,
    search_target: SocketAddr,
    network_reachable: bool,
) -> &'static Arc<DlnaServer> {
    if let Some(s) = dlna::installed() {
        return s;
    }
    let hub = streams::hub(state).await.clone();
    let server = DlnaServer::new(hub, search_target);
    server.set_network_reachable(network_reachable);
    let _ = dlna::install(server);
    dlna::installed().expect("installed")
}

/// Know the saved renderers (at start-up, before zones). Problems are
/// returned as warnings.
pub fn restore(renderers: &[DlnaRendererConfig]) -> Vec<String> {
    let Some(server) = dlna::installed() else {
        return Vec::new();
    };
    renderers
        .iter()
        .filter_map(|r| {
            server
                .remember(&r.into())
                .err()
                .map(|e| format!("stored DLNA renderer {} ignored: {e}", r.udn))
        })
        .collect()
}

/// Save what is needed to use the DLNA renderers among `zones` later.
pub fn remember_zones(cfg: &mut DaemonConfig, zones: &[String]) {
    let Some(server) = dlna::installed() else {
        return;
    };
    for udn in zones.iter().filter_map(|z| z.strip_prefix(dlna::PREFIX)) {
        if let Some(r) = server.remembered(udn) {
            cfg.dlna.retain(|c| c.udn != udn);
            cfg.dlna.push(r.into());
        }
    }
}

/// Why renderers among `zones` may not play, for the zones API.
pub fn zone_warnings(zones: &[String]) -> Vec<String> {
    let Some(server) = dlna::installed() else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    for udn in zones.iter().filter_map(|z| z.strip_prefix(dlna::PREFIX)) {
        let Some(st) = server.status(udn) else {
            continue;
        };
        let local = st.address.is_some_and(|a| a.is_loopback());
        if !server.network_reachable() && !local {
            warnings.push(format!("{}: {}", st.name, dlna::UNREACHABLE));
        } else if !st.online {
            warnings.push(format!(
                "{}: not seen on the network lately; it plays when it is reachable",
                st.name
            ));
        }
    }
    warnings
}

fn server() -> Result<&'static Arc<DlnaServer>, ApiError> {
    dlna::installed().ok_or_else(|| {
        error(
            StatusCode::CONFLICT,
            "DLNA renderers are off (the daemon was started with --no-dlna)",
        )
    })
}

#[derive(Serialize)]
pub struct DlnaView {
    /// DLNA support is on in this daemon.
    pub enabled: bool,
    /// Searching the network periodically.
    pub discovering: bool,
    /// Devices on the network can reach the daemon (renderers can fetch
    /// their streams).
    pub network_reachable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    pub renderers: Vec<RendererStatus>,
}

fn view() -> DlnaView {
    match dlna::installed() {
        Some(s) => DlnaView {
            enabled: true,
            discovering: s.discovering(),
            network_reachable: s.network_reachable(),
            warning: (!s.network_reachable()).then(|| {
                format!(
                    "Renderers on other devices cannot play: {}",
                    dlna::UNREACHABLE
                )
            }),
            renderers: s.statuses(),
        },
        None => DlnaView {
            enabled: false,
            discovering: false,
            network_reachable: false,
            warning: None,
            renderers: Vec::new(),
        },
    }
}

/// GET /api/v1/dlna - The DLNA renderers
pub async fn list_renderers() -> Json<DlnaView> {
    Json(view())
}

/// POST /api/v1/dlna/search - Search now (takes a few seconds)
pub async fn search() -> Result<Json<DlnaView>, ApiError> {
    let server = server()?;
    tokio::task::spawn_blocking(move || server.search())
        .await
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("SSDP search: {e}"),
            )
        })?;
    Ok(Json(view()))
}

fn status(udn: &str) -> Result<RendererStatus, ApiError> {
    server()?
        .status(udn)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no renderer {udn}")))
}

/// GET /api/v1/dlna/{udn} - One renderer
pub async fn get_renderer(Path(udn): Path<String>) -> Result<Json<RendererStatus>, ApiError> {
    status(&udn).map(Json)
}

#[derive(Deserialize)]
pub struct RendererUpdate {
    /// How much the renderer buffers, 0-30000 ms.
    pub buffer_ms: Option<u32>,
    /// `flac`, `wav`, `l16`, or `auto`.
    pub format: Option<String>,
}

/// POST /api/v1/dlna/{udn} - Change a renderer's buffering or format
pub async fn update_renderer(
    State(state): State<AppState>,
    Path(udn): Path<String>,
    Json(req): Json<RendererUpdate>,
) -> Result<Json<RendererStatus>, ApiError> {
    let server = server()?;
    let current = status(&udn)?;
    let format = match req.format.as_deref() {
        None => current.format,
        Some("auto") => None,
        Some(f) => Some(StreamFormat::from_ext(f).ok_or_else(|| {
            error(
                StatusCode::BAD_REQUEST,
                format!("format is flac, wav, l16 or auto; got {f:?}"),
            )
        })?),
    };
    let settings = RendererSettings {
        buffer_ms: req.buffer_ms.unwrap_or(current.buffer_ms),
        format,
    };
    server
        .set_settings(&udn, settings)
        .map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
    // A new buffer changes the sink's lead and latency: reopen it, by
    // taking it out of the zones and back (the renderer is not stopped in
    // between).
    let id = current.id.clone();
    let audio = state.engine.read().await.audio();
    let zones = audio.snapshot().zones;
    if current.in_use
        && zones.contains(&id)
        && req.buffer_ms.is_some_and(|b| b != current.buffer_ms)
    {
        let a = audio.clone();
        let without: Vec<String> = zones.iter().filter(|z| **z != id).cloned().collect();
        let reopened = tokio::task::spawn_blocking(move || {
            a.set_zones(without)?;
            a.set_zones(zones)
        })
        .await;
        if !matches!(reopened, Ok(Ok(()))) {
            tracing::warn!("DLNA {udn}: could not reopen the zone with the new buffering");
        }
    }
    if let Some(r) = server.remembered(&udn) {
        state
            .remember(move |cfg| {
                cfg.dlna.retain(|c| c.udn != r.udn);
                cfg.dlna.push(r.into());
            })
            .await;
    }
    status(&udn).map(Json)
}

#[derive(Serialize, Deserialize)]
pub struct VolumeBody {
    pub volume: u8,
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| error(StatusCode::BAD_GATEWAY, e))
}

/// GET /api/v1/dlna/{udn}/volume - The renderer's volume
pub async fn get_volume(Path(udn): Path<String>) -> Result<Json<VolumeBody>, ApiError> {
    let server = server()?;
    status(&udn)?;
    let volume = blocking(move || server.volume(&udn)).await?;
    Ok(Json(VolumeBody { volume }))
}

/// POST /api/v1/dlna/{udn}/volume - Set the renderer's volume
pub async fn set_volume(
    Path(udn): Path<String>,
    Json(req): Json<VolumeBody>,
) -> Result<Json<VolumeBody>, ApiError> {
    let server = server()?;
    status(&udn)?;
    if req.volume > 100 {
        return Err(error(StatusCode::BAD_REQUEST, "volume is 0-100"));
    }
    let v = req.volume;
    blocking(move || server.set_volume(&udn, v)).await?;
    Ok(Json(VolumeBody { volume: v }))
}
