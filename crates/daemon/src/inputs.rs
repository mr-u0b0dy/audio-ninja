// SPDX-License-Identifier: Apache-2.0

//! How each microphone, line in and other input is used: whether background
//! noise is taken out of it (`POST /api/v1/input/noise-reduction`). Kept by
//! the input's name, so it holds whenever that input plays.

use audio_ninja::denoise::{Cleaner, NoiseReduction};
use audio_ninja::live::LiveInput;
use audio_ninja::system_audio;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::api::{error_response, ApiError};
use crate::AppState;

/// An input with a setting of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputConfig {
    /// As the system calls it.
    pub name: String,
    pub noise_reduction: NoiseReduction,
}

/// Whether an input of this type can have noise in it. What the computer
/// plays has none that isn't part of it.
pub fn may_be_noisy(device_type: &str) -> bool {
    !matches!(device_type, "loopback" | "monitor")
}

/// What is chosen for the input called `name`.
pub fn noise_reduction(state: &AppState, name: &str) -> NoiseReduction {
    let saved = state.config_view().map(|v| v.config.inputs);
    let saved = saved.unwrap_or_default();
    let input = saved.iter().find(|i| i.name == name);
    input.map_or(NoiseReduction::Off, |i| i.noise_reduction)
}

/// Set up an input that was just opened. It plays with its noise rather than
/// not at all.
pub fn prepare(input: &mut LiveInput, level: NoiseReduction) {
    if input.captures().is_some() {
        return;
    }
    let info = input.info();
    match Cleaner::new(level, info.sample_rate, info.channels) {
        Ok(cleaner) => input.set_cleaner(cleaner.map(Box::new)),
        Err(e) => warn!("no noise reduction for {}: {e}", input.name()),
    }
}

#[derive(Deserialize)]
pub struct NoiseReductionRequest {
    /// An id or name from `GET /input/devices`; otherwise the input that
    /// plays.
    #[serde(default)]
    pub device: Option<String>,
    pub level: NoiseReduction,
}

#[derive(Serialize)]
pub struct NoiseReductionResponse {
    pub device: String,
    pub level: NoiseReduction,
    /// The input plays now, and the change can be heard.
    pub playing: bool,
}

/// POST /api/v1/input/noise-reduction - Take background noise out of an input
///
/// Saved for that input. If it plays now, it changes at once.
pub async fn set_noise_reduction(
    State(state): State<AppState>,
    Json(req): Json<NoiseReductionRequest>,
) -> Result<Json<NoiseReductionResponse>, ApiError> {
    let level = req.level;
    let audio = state.engine.read().await.audio();
    let snap = audio.snapshot();
    // A receiver plays through a live input too, but none of ours.
    let receiving = state.receivers.playing(&snap).is_some();
    let live = snap.live.map(|l| l.device).filter(|_| !receiving);
    let name = match req.device {
        None => live.clone().ok_or_else(|| {
            error_response(
                StatusCode::CONFLICT,
                "no input plays; say which one is meant",
            )
        })?,
        Some(device) => {
            let known = state.engine.write().await.enumerate_input_devices();
            let known = known.unwrap_or_default();
            let found = known.iter().find(|d| d.id == device || d.name == device);
            if found.is_some_and(|d| !may_be_noisy(&d.device_type)) {
                return Err(error_response(
                    StatusCode::BAD_REQUEST,
                    "what a computer plays has no background noise to take out",
                ));
            }
            // One that is unplugged keeps its setting, and may change it.
            let saved = noise_reduction(&state, &device) != NoiseReduction::Off;
            match found {
                Some(d) => d.name.clone(),
                None if saved || live.as_ref() == Some(&device) => device,
                None => {
                    return Err(error_response(
                        StatusCode::NOT_FOUND,
                        format!("no input {device:?}"),
                    ))
                }
            }
        }
    };
    if system_audio::is_system(&name) || name == system_audio::DEVICE_NAME {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "what a computer plays has no background noise to take out",
        ));
    }

    let playing = live.as_ref() == Some(&name);
    if let (true, Some(media)) = (playing, snap.media) {
        let device = name.clone();
        let changed = tokio::task::spawn_blocking(move || {
            let cleaner = Cleaner::new(level, media.sample_rate, media.channels)?;
            audio
                .set_cleaner(device, cleaner)
                .map_err(|e| e.to_string())
        });
        changed
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r)
            .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }
    let saved = name.clone();
    state
        .remember(move |cfg| {
            cfg.inputs.retain(|i| i.name != saved);
            if level != NoiseReduction::Off {
                cfg.inputs.push(InputConfig {
                    name: saved,
                    noise_reduction: level,
                });
            }
        })
        .await;
    Ok(Json(NoiseReductionResponse {
        device: name,
        level,
        playing,
    }))
}
