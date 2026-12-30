// SPDX-License-Identifier: Apache-2.0

//! The speakers on the network: Audio Ninja speakers, Snapcast clients,
//! Sendspin players, DLNA renderers and Google Cast devices.
//!
//! They join by themselves, so this only looks at who is there. Each is also
//! an output with the same id (`GET /sinks`), and playing on one goes by that.

use audio_ninja::sink::{self, cast, dlna, rtp, sendspin, snapcast, SinkKind};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Serialize;
use serde_json::{json, Value};

use crate::api::{error_response, ApiError};
use crate::audio_engine::{EngineSnapshot, PlayState, SinkStatus};
use crate::AppState;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeakerInfo {
    /// The id of its output, such as `rtp:kitchen`.
    pub id: String,
    pub name: String,
    pub kind: SinkKind,
    /// It is there now. One that isn't is listed while speakers of the layout
    /// are wired to it, or while its settings are kept.
    pub online: bool,
    /// Something plays, and this speaker gets its share.
    pub playing: bool,
}

/// Every network speaker that is known, by id.
pub fn known(snap: &EngineSnapshot) -> Vec<SpeakerInfo> {
    let mut found: Vec<(String, String, SinkKind, bool)> = Vec::new();
    // These three list who is connected.
    let connected = [
        rtp::installed().map(|s| s.speakers()),
        snapcast::installed().map(|s| s.clients()),
        sendspin::installed().map(|s| s.players()),
    ];
    for s in connected.into_iter().flatten().flatten() {
        found.push((s.id, s.name, s.kind, true));
    }
    if let Some(server) = dlna::installed() {
        let all = server.statuses().into_iter();
        found.extend(all.map(|r| (r.id, r.name, SinkKind::Dlna, r.online)));
    }
    if let Some(server) = cast::installed() {
        let all = server.statuses().into_iter();
        found.extend(all.map(|d| (d.id, d.name, SinkKind::Cast, d.online)));
    }
    // Wired, but away.
    for id in snap.routes.iter().map(|r| &r.sink_id) {
        if found.iter().any(|f| f.0 == *id) {
            continue;
        }
        let kind = match id {
            _ if id.starts_with(rtp::PREFIX) => SinkKind::NetworkSpeaker,
            _ if id.starts_with(snapcast::PREFIX) => SinkKind::Snapcast,
            _ if id.starts_with(sendspin::PREFIX) => SinkKind::Sendspin,
            _ => continue,
        };
        let name = sink::probe_sink(id).map_or_else(|_| id.clone(), |info| info.name);
        found.push((id.clone(), name, kind, false));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
        .into_iter()
        .map(|(id, name, kind, online)| SpeakerInfo {
            playing: online
                && snap.state == PlayState::Playing
                && (snap.sinks.iter().any(|s| s.id == id)
                    || snap
                        .listeners
                        .iter()
                        .any(|l| l.id == id && l.problem.is_none())),
            id,
            name,
            kind,
            online,
        })
        .collect()
}

/// The speakers whose output is open, with how it does.
fn open(snap: &EngineSnapshot) -> Vec<(SpeakerInfo, &SinkStatus)> {
    known(snap)
        .into_iter()
        .filter_map(|s| {
            let sink = snap.sinks.iter().find(|o| o.id == s.id)?;
            Some((s, sink))
        })
        .collect()
}

async fn snapshot(state: &AppState) -> EngineSnapshot {
    state.engine.read().await.audio().snapshot()
}

fn find(snap: &EngineSnapshot, id: &str) -> Result<SpeakerInfo, ApiError> {
    known(snap)
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| error_response(StatusCode::NOT_FOUND, format!("no network speaker {id}")))
}

/// GET /api/v1/speakers
pub async fn list(State(state): State<AppState>) -> Json<Vec<SpeakerInfo>> {
    Json(known(&snapshot(&state).await))
}

/// POST /api/v1/speakers/discover
///
/// Deprecated, does nothing: network speakers join by themselves. Kept so that
/// existing clients don't get an error.
pub async fn discover() -> StatusCode {
    StatusCode::ACCEPTED
}

/// GET /api/v1/speakers/:id
pub async fn get_one(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SpeakerInfo>, ApiError> {
    find(&snapshot(&state).await, &id).map(Json)
}

/// DELETE /api/v1/speakers/:id
///
/// Deprecated, always refused: a speaker is listed for as long as it is there.
pub async fn remove(State(state): State<AppState>, Path(id): Path<String>) -> ApiError {
    match find(&snapshot(&state).await, &id) {
        Err(e) => e,
        Ok(s) if s.online => error_response(
            StatusCode::CONFLICT,
            format!(
                "{} is on the network: turn it off, and it leaves the list",
                s.name
            ),
        ),
        Ok(s) => error_response(
            StatusCode::CONFLICT,
            format!(
                "{} is in the setup: wire its speakers to another output",
                s.name
            ),
        ),
    }
}

/// GET /api/v1/speakers/:id/stats - The counters of its output
pub async fn stats(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SinkStatus>, ApiError> {
    let snap = snapshot(&state).await;
    let speaker = find(&snap, &id)?;
    match snap.sinks.into_iter().find(|s| s.id == id) {
        Some(sink) => Ok(Json(sink)),
        None => Err(error_response(
            StatusCode::CONFLICT,
            format!("nothing has been played on {} yet", speaker.name),
        )),
    }
}

/// GET /api/v1/stats/sync - How far the output to each speaker is off
pub async fn sync(State(state): State<AppState>) -> Json<Value> {
    Json(sync_view(&snapshot(&state).await))
}

fn sync_view(snap: &EngineSnapshot) -> Value {
    let states: Vec<_> = open(snap)
        .into_iter()
        .map(|(s, sink)| {
            let status = sync_status(sink.timeline_error_ms);
            (s, sink.timeline_error_ms, status)
        })
        .collect();
    let any = |status: &str| states.iter().any(|(_, _, s)| *s == status);
    let overall = match () {
        _ if states.is_empty() => "no_speakers",
        _ if any("unlocked") => "unlocked",
        _ if any("drift") => "drift",
        _ if any("locked") => "locked",
        _ => "stopped",
    };
    let speakers: Vec<Value> = states
        .iter()
        .map(|(s, error, status)| {
            json!({ "id": s.id, "name": s.name, "sync_error_ms": error, "status": status })
        })
        .collect();
    json!({ "speakers": speakers, "overall_status": overall })
}

/// `None` while nothing plays.
fn sync_status(error_ms: Option<f64>) -> &'static str {
    match error_ms.map(f64::abs) {
        None => "stopped",
        Some(e) if e < 5.0 => "locked",
        Some(e) if e < 20.0 => "drift",
        Some(_) => "unlocked",
    }
}

/// Time from decoding to the speaker for each one whose output is open: the
/// first fields of `GET /stats/latency`.
pub fn latency_view(snap: &EngineSnapshot) -> Value {
    let samples: Vec<f64> = open(snap)
        .iter()
        .map(|(_, sink)| sink.total_latency_ms)
        .collect();
    if samples.is_empty() {
        return json!({ "min_ms": 0.0, "max_ms": 0.0, "mean_ms": 0.0, "stddev_ms": 0.0,
                       "samples": [], "speaker_count": 0 });
    }
    let n = samples.len() as f64;
    let mean = samples.iter().sum::<f64>() / n;
    let variance = samples.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    json!({
        "min_ms": samples.iter().copied().fold(f64::INFINITY, f64::min),
        "max_ms": samples.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "mean_ms": mean,
        "stddev_ms": variance.sqrt(),
        "speaker_count": samples.len(),
        "samples": samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_status_follows_the_error() {
        assert_eq!(sync_status(None), "stopped");
        assert_eq!(sync_status(Some(-0.4)), "locked");
        assert_eq!(sync_status(Some(-12.0)), "drift");
        assert_eq!(sync_status(Some(80.0)), "unlocked");
    }
}
