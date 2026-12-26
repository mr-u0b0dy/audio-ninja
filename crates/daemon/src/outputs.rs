// SPDX-License-Identifier: Apache-2.0

//! How the outputs of this computer are used: `POST /api/v1/sinks/use`.
//!
//! A Bluetooth output plays a stereo mix of everything (a stereo zone) unless
//! it is made one speaker of the layout; then everything else waits for it.
//! Any other output with two channels can be marked as a stereo zone.

use axum::extract::{Json, State};
use axum::http::StatusCode;
use serde::{Deserialize, Deserializer, Serialize};

use audio_ninja::router::Route;
use audio_ninja::sink::{
    check_output_settings, output_settings, probe_wired, set_output_settings, OutputSettings,
    OutputUse, SinkInfo,
};

use crate::audio_engine::{AudioEngineHandle, ControlError};
use crate::persist::DaemonConfig;
use crate::AppState;

type ApiError = (StatusCode, Json<serde_json::Value>);

/// What was chosen for one output; what is missing is left to the daemon.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalOutputConfig {
    pub sink_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<bool>,
    /// `speakers`, `stereo_zone` or `one_speaker`. Kept as text, so that a use
    /// this version does not know costs that one setting, not the whole file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_as: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
}

impl LocalOutputConfig {
    fn new(sink_id: &str, s: OutputSettings) -> Self {
        Self {
            sink_id: sink_id.to_string(),
            bluetooth: s.bluetooth,
            use_as: s.use_as.map(|u| u.name().to_string()),
            latency_ms: s.latency_ms,
        }
    }
}

impl DaemonConfig {
    /// Record what was chosen for an output. Nothing chosen is not stored.
    pub fn set_local_output(&mut self, sink_id: &str, chosen: OutputSettings) {
        self.outputs.retain(|o| o.sink_id != sink_id);
        if chosen != OutputSettings::default() {
            self.outputs.push(LocalOutputConfig::new(sink_id, chosen));
        }
    }
}

/// Apply the stored choices, before anything opens an output. Problems are
/// returned as warnings.
pub fn restore(outputs: &[LocalOutputConfig]) -> Vec<String> {
    let mut warnings = Vec::new();
    for o in outputs {
        let use_as = o.use_as.as_deref().and_then(OutputUse::from_name);
        if let (Some(name), None) = (&o.use_as, use_as) {
            warnings.push(format!("stored use {name:?} of {} is unknown", o.sink_id));
        }
        let chosen = OutputSettings {
            bluetooth: o.bluetooth,
            use_as,
            latency_ms: o.latency_ms,
        };
        if let Err(e) = set_output_settings(&o.sink_id, chosen) {
            warnings.push(format!("stored output setting ignored: {e}"));
        }
    }
    warnings
}

/// The stored routes without those to Bluetooth outputs that are not one
/// speaker: a setup from before those were told apart. Each one left out is a
/// warning; the rest of the room plays on. Asks the system about its devices.
pub fn playable_routes(routes: &[Route]) -> (Vec<Route>, Vec<String>) {
    let mut warnings = Vec::new();
    let playable = routes.iter().filter(|r| {
        let local = probe_wired(&r.sink_id).ok().and_then(|s| s.local);
        let zone = local.is_some_and(|l| l.bluetooth && l.use_as == OutputUse::StereoZone);
        if zone {
            warnings.push(format!(
                "{} is wired to {}, a Bluetooth output, which plays a stereo mix of everything: \
                 turn it on as a stereo zone, or choose to use it as one speaker",
                r.speaker_id, r.sink_id
            ));
        }
        !zone
    });
    (playable.cloned().collect(), warnings)
}

/// Fields that are left out stay as they are; `null` leaves them to the daemon.
#[derive(Deserialize)]
pub struct UseRequest {
    pub sink_id: String,
    #[serde(default, deserialize_with = "given")]
    pub use_as: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    pub bluetooth: Option<Option<bool>>,
    #[serde(default, deserialize_with = "given")]
    pub latency_ms: Option<Option<u32>>,
}

fn given<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Serialize)]
pub struct UseView {
    /// The output as it is used now.
    pub sink: SinkInfo,
    /// What that costs, for an output that everything waits for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// What to know before a Bluetooth output is used as one speaker.
pub fn warning(sink: &SinkInfo) -> Option<String> {
    let local = sink.local?;
    (local.use_as == OutputUse::OneSpeaker).then(|| {
        format!(
            "While {} is one speaker, everything plays about {} ms later to stay in time with it, \
             and its sync can wander.",
            sink.name, local.expected_latency_ms
        )
    })
}

/// POST /api/v1/sinks/use - Choose how an output of this computer is used
pub async fn set_use(
    State(state): State<AppState>,
    Json(req): Json<UseRequest>,
) -> Result<Json<UseView>, ApiError> {
    let id = req.sink_id.clone();
    let mut chosen = output_settings(&id);
    if let Some(use_as) = &req.use_as {
        chosen.use_as = match use_as.as_deref() {
            None => None,
            Some(name) => Some(OutputUse::from_name(name).ok_or_else(|| {
                let names = OutputUse::NAMES.join(", ");
                error(
                    StatusCode::BAD_REQUEST,
                    format!("use_as is {names} or null; got {name:?}"),
                )
            })?),
        };
    }
    chosen.bluetooth = req.bluetooth.unwrap_or(chosen.bluetooth);
    chosen.latency_ms = req.latency_ms.unwrap_or(chosen.latency_ms);

    let audio = state.engine.read().await.audio();
    let sink_id = id.clone();
    let (sink, zones) = tokio::task::spawn_blocking(move || apply(&audio, &sink_id, chosen))
        .await
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| {
            let code = match e {
                ControlError::NotFound(_) => StatusCode::NOT_FOUND,
                ControlError::Invalid(_) => StatusCode::BAD_REQUEST,
                ControlError::Conflict(_) => StatusCode::CONFLICT,
            };
            error(code, e.to_string())
        })?;
    state
        .remember(move |cfg| {
            cfg.set_local_output(&id, chosen);
            if let Some(zones) = zones {
                cfg.zones = zones;
            }
        })
        .await;
    Ok(Json(UseView {
        warning: warning(&sink),
        sink,
    }))
}

/// Use `id` as chosen from now on. Returns it as it is then, and the zones if
/// it had to be taken out of them. If that fails, all is as before.
fn apply(
    audio: &AudioEngineHandle,
    id: &str,
    chosen: OutputSettings,
) -> Result<(SinkInfo, Option<Vec<String>>), ControlError> {
    let sink = check_output_settings(id, chosen)?;
    let is_zone = sink.capabilities.stereo_zone;
    let snap = audio.snapshot();
    let wired: Vec<&str> = snap
        .routes
        .iter()
        .filter(|r| r.sink_id == id)
        .map(|r| r.speaker_id.as_str())
        .collect();
    let alone = sink.capabilities.max_channels == 1;
    if (is_zone && !wired.is_empty()) || (alone && wired.len() > 1) {
        return Err(ControlError::Conflict(format!(
            "{} is wired to {id}: wire that to something else first",
            wired.join(" and ")
        )));
    }
    let before = set_output_settings(id, chosen)?;
    let keep = (!is_zone && snap.zones.iter().any(|z| z == id)).then(|| {
        let zones = snap.zones.iter().filter(|z| *z != id);
        zones.cloned().collect::<Vec<_>>()
    });
    let done = match &keep {
        Some(zones) => audio.set_zones(zones.clone()),
        None => Ok(()),
    }
    .and_then(|()| audio.reopen_sink(id.to_string()));
    if let Err(e) = done {
        set_output_settings(id, before)?;
        if keep.is_some() {
            let _ = audio.set_zones(snap.zones);
        }
        let _ = audio.reopen_sink(id.to_string());
        return Err(match e {
            ControlError::Conflict(_) => e,
            other => ControlError::Conflict(other.to_string()),
        });
    }
    Ok((sink, keep))
}

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}
