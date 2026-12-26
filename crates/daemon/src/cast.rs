// SPDX-License-Identifier: Apache-2.0

//! Google Cast speakers, displays and speaker groups as stereo zones.
//!
//! Devices found on the network are `cast:<id>` sinks in `GET /sinks`.
//! Putting one in the zones (`POST /api/v1/zones`) starts Google's media
//! receiver on it and has it play its own HTTP stream.
//!
//! - `GET /api/v1/cast`: the devices and whether they can reach the daemon.
//! - `POST /api/v1/cast/search`: listen for a few seconds and list them.
//! - `GET /api/v1/cast/{id}`, `POST /api/v1/cast/{id}`: one device; set its
//!   buffering (`buffer_ms`, the delay the user tunes) and format.
//! - `POST /api/v1/cast/{id}/start`: play there again, after something else
//!   took the device over.
//! - `GET|POST /api/v1/cast/{id}/volume`: its volume, 0-100.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use audio_ninja::sink::cast::{self, CastServer, DeviceSettings, DeviceStatus, RememberedDevice};
use audio_ninja::sink::http_stream::StreamFormat;

use crate::persist::{CastDeviceConfig, DaemonConfig};
use crate::{streams, AppState};

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

/// Install the process's Cast server. `network_reachable`: the API listens
/// beyond loopback, so devices can fetch streams.
pub async fn install(state: &AppState, network_reachable: bool) -> &'static Arc<CastServer> {
    if let Some(s) = cast::installed() {
        return s;
    }
    let server = CastServer::new(streams::hub(state).await.clone());
    server.set_network_reachable(network_reachable);
    let _ = cast::install(server);
    cast::installed().expect("installed")
}

/// Know the saved devices (at start-up, before zones). Problems are returned
/// as warnings.
pub fn restore(devices: &[CastDeviceConfig]) -> Vec<String> {
    let Some(server) = cast::installed() else {
        return Vec::new();
    };
    devices
        .iter()
        .filter_map(|d| {
            RememberedDevice::try_from(d)
                .and_then(|d| server.remember(&d))
                .err()
                .map(|e| format!("stored Cast device {} ignored: {e}", d.name))
        })
        .collect()
}

/// The Cast devices among `zones`.
fn devices(zones: &[String]) -> impl Iterator<Item = &str> {
    zones.iter().filter_map(|z| z.strip_prefix(cast::PREFIX))
}

/// Save what is needed to use the Cast devices among `zones` later.
pub fn remember_zones(cfg: &mut DaemonConfig, zones: &[String]) {
    let Some(server) = cast::installed() else {
        return;
    };
    for id in devices(zones) {
        if let Some(d) = server.remembered(id) {
            cfg.cast.retain(|c| c.id != id);
            cfg.cast.push(d.into());
        }
    }
}

/// The user just put these devices in the zones: play on them even if
/// something else took them over a moment ago.
pub fn zones_added(before: &[String], now: &[String]) {
    let Some(server) = cast::installed() else {
        return;
    };
    for id in devices(now).filter(|id| !devices(before).any(|b| b == *id)) {
        server.retake(id);
    }
}

/// Why devices among `zones` may not play, for the zones API.
pub fn zone_warnings(zones: &[String]) -> Vec<String> {
    let Some(server) = cast::installed() else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    for st in devices(zones).filter_map(|id| server.status(id)) {
        if !server.network_reachable() && !st.address.ip().is_loopback() {
            warnings.push(format!("{}: {}", st.name, cast::UNREACHABLE));
        } else if !st.online {
            warnings.push(format!(
                "{}: not seen on the network lately; it plays when it is reachable",
                st.name
            ));
        }
    }
    warnings
}

fn server() -> Result<&'static Arc<CastServer>, ApiError> {
    cast::installed()
        .ok_or_else(|| error(StatusCode::CONFLICT, "Google Cast is off in this daemon"))
}

#[derive(Serialize)]
pub struct CastView {
    /// Google Cast support is on in this daemon.
    pub enabled: bool,
    /// Following the devices' announcements.
    pub discovering: bool,
    /// Devices on the network can reach the daemon (they can fetch their
    /// streams).
    pub network_reachable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    pub devices: Vec<DeviceStatus>,
}

/// GET /api/v1/cast - The Google Cast devices
pub async fn list_devices() -> Json<CastView> {
    let server = cast::installed();
    let network_reachable = server.is_some_and(|s| s.network_reachable());
    Json(CastView {
        enabled: server.is_some(),
        discovering: server.is_some_and(|s| s.discovering()),
        network_reachable,
        warning: (server.is_some() && !network_reachable)
            .then(|| format!("Cast devices cannot play: {}", cast::UNREACHABLE)),
        devices: server.map(|s| s.statuses()).unwrap_or_default(),
    })
}

/// POST /api/v1/cast/search - Listen for devices now (takes a few seconds)
pub async fn search() -> Result<Json<CastView>, ApiError> {
    let server = server()?;
    tokio::task::spawn_blocking(move || server.search())
        .await
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("mDNS search: {e}"),
            )
        })?;
    Ok(list_devices().await)
}

fn status(id: &str) -> Result<DeviceStatus, ApiError> {
    server()?
        .status(id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no Cast device {id}")))
}

/// GET /api/v1/cast/{id} - One device
pub async fn get_device(Path(id): Path<String>) -> Result<Json<DeviceStatus>, ApiError> {
    status(&id).map(Json)
}

#[derive(Deserialize)]
pub struct DeviceUpdate {
    /// How much the device buffers, 0-30000 ms.
    pub buffer_ms: Option<u32>,
    /// `wav`, `flac`, or `auto`.
    pub format: Option<String>,
}

/// POST /api/v1/cast/{id} - Change a device's buffering or format
pub async fn update_device(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DeviceUpdate>,
) -> Result<Json<DeviceStatus>, ApiError> {
    let server = server()?;
    let current = status(&id)?;
    let format = match req.format.as_deref() {
        None => current.format,
        Some("auto") => None,
        Some(f) => Some(StreamFormat::from_ext(f).ok_or_else(|| {
            error(
                StatusCode::BAD_REQUEST,
                format!("format is wav, flac or auto; got {f:?}"),
            )
        })?),
    };
    let buffer_ms = req.buffer_ms.unwrap_or(current.buffer_ms);
    server
        .set_settings(&id, DeviceSettings { buffer_ms, format })
        .map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
    if buffer_ms != current.buffer_ms {
        // The device itself goes on playing meanwhile.
        if let Err((_, Json(e))) = streams::reopen_zone(&state, &current.id).await {
            tracing::warn!("Cast {id}: could not reopen the zone with the new buffering: {e}");
        }
    }
    if let Some(d) = server.remembered(&id) {
        state
            .remember(move |cfg| {
                cfg.cast.retain(|c| c.id != d.id);
                cfg.cast.push(d.into());
            })
            .await;
    }
    status(&id).map(Json)
}

/// POST /api/v1/cast/{id}/start - Play on a device in the zones again, in
/// place of whatever runs on it now
pub async fn start_device(Path(id): Path<String>) -> Result<Json<DeviceStatus>, ApiError> {
    status(&id)?;
    server()?
        .resume(&id)
        .map_err(|e| error(StatusCode::CONFLICT, e))?;
    status(&id).map(Json)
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

/// GET /api/v1/cast/{id}/volume - The device's volume
pub async fn get_volume(Path(id): Path<String>) -> Result<Json<VolumeBody>, ApiError> {
    let server = server()?;
    status(&id)?;
    let volume = blocking(move || server.volume(&id)).await?;
    Ok(Json(VolumeBody { volume }))
}

/// POST /api/v1/cast/{id}/volume - Set the device's volume
pub async fn set_volume(
    Path(id): Path<String>,
    Json(req): Json<VolumeBody>,
) -> Result<Json<VolumeBody>, ApiError> {
    let server = server()?;
    status(&id)?;
    if req.volume > 100 {
        return Err(error(StatusCode::BAD_REQUEST, "volume is 0-100"));
    }
    let volume = req.volume;
    blocking(move || server.set_volume(&id, volume)).await?;
    Ok(Json(VolumeBody { volume }))
}
