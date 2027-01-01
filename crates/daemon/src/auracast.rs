// SPDX-License-Identifier: Apache-2.0

//! The Auracast broadcast (experimental, Linux, and only in a build with the
//! `auracast` feature). It is made in [`audio_ninja::auracast`].
//!
//! - `GET /api/v1/auracast`: the settings, and how the broadcast goes.
//! - `POST /api/v1/auracast`: turn it on or off, or change it.
//!
//! What plays on it is the output `bluetooth:auracast`, which is there while
//! the broadcast is on and is used like a Bluetooth speaker.
//!
//! The settings are kept in the setup file (`[auracast]`), the code not: it is
//! in a file of its own that only the user can read, and no answer has it.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use audio_ninja::auracast::{self, Broadcast, Broadcaster, Quality, State as Progress, SINK_ID};

use crate::auth::TokenFile;
use crate::AppState;

/// The code's file, next to the setup file.
pub const CODE_FILE: &str = "auracast-code";
const DEFAULT_NAME: &str = "Audio Ninja";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// `[auracast]` in the setup file. The code isn't in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuracastConfig {
    pub enabled: bool,
    pub name: String,
    pub quality: Quality,
}

impl Default for AuracastConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            name: DEFAULT_NAME.into(),
            quality: Quality::default(),
        }
    }
}

impl AuracastConfig {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Default)]
pub struct AuracastService {
    config: Mutex<AuracastConfig>,
    code: Mutex<Option<String>>,
    /// `None` when nothing is saved.
    code_file: Option<TokenFile>,
    broadcaster: Mutex<Option<Broadcaster>>,
    /// The last one, while it ends.
    ending: Mutex<Option<JoinHandle<()>>>,
    /// Held while the settings change.
    gate: tokio::sync::Mutex<()>,
}

impl AuracastService {
    /// Keep the code next to the setup file at `setup`.
    pub fn saved_with(setup: &Path) -> Self {
        Self {
            code_file: Some(TokenFile::new(setup.with_file_name(CODE_FILE))),
            ..Self::default()
        }
    }

    /// Take over the saved settings, and go on broadcasting. Problems are
    /// returned as warnings.
    pub fn restore(&self, cfg: &AuracastConfig) -> Vec<String> {
        let mut warnings = Vec::new();
        *lock(&self.config) = cfg.clone();
        match self.code_file.as_ref().map(TokenFile::load) {
            Some(Ok(code)) => *lock(&self.code) = code,
            Some(Err(e)) => {
                // Not without the code: then anyone could listen.
                lock(&self.config).enabled = false;
                warnings.push(format!(
                    "the code of the Auracast broadcast could not be read, so it is off: {e}"
                ));
            }
            None => {}
        }
        let code = lock(&self.code).clone();
        let valid = auracast::check_name(&cfg.name)
            .and_then(|()| code.as_deref().map_or(Ok(()), auracast::check_code));
        if let Err(e) = valid {
            lock(&self.config).enabled = false;
            warnings.push(format!("stored Auracast settings not used: {e}"));
        }
        if lock(&self.config).enabled {
            match auracast::unavailable() {
                Some(why) => warnings.push(format!("no Auracast broadcast: {why}")),
                None => self.start(false),
            }
        }
        warnings
    }

    fn start(&self, changed: bool) {
        let cfg = lock(&self.config).clone();
        let broadcast = Broadcast {
            name: cfg.name,
            code: lock(&self.code).clone(),
            quality: cfg.quality,
        };
        let before = lock(&self.ending).take();
        *lock(&self.broadcaster) = Some(Broadcaster::start(broadcast, changed, before));
    }

    fn stop(&self, forget: bool) {
        if let Some(broadcaster) = lock(&self.broadcaster).take() {
            *lock(&self.ending) = broadcaster.stop(forget);
        }
    }

    /// Go off the air, and wait until that is done: some seconds.
    pub fn shut_down(&self) {
        self.stop(false);
        if let Some(ending) = lock(&self.ending).take() {
            let _ = ending.join();
        }
    }

    fn set_code(&self, new: Option<String>) -> std::io::Result<()> {
        if let Some(file) = &self.code_file {
            match &new {
                Some(code) => file.save(code)?,
                None => match std::fs::remove_file(file.path()) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                },
            }
        }
        *lock(&self.code) = new;
        Ok(())
    }

    pub fn view(&self) -> AuracastView {
        let cfg = lock(&self.config).clone();
        let unavailable = auracast::unavailable();
        let state = lock(&self.broadcaster).as_ref().map(Broadcaster::state);
        let (state, problem) = match state {
            None => (Stage::Off, None),
            Some(Progress::Starting) => (Stage::Starting, None),
            Some(Progress::OnAir) => (Stage::OnAir, None),
            Some(Progress::Problem(why)) => (Stage::Problem, Some(why)),
        };
        AuracastView {
            available: unavailable.is_none(),
            unavailable: unavailable.map(Into::into),
            enabled: cfg.enabled && unavailable.is_none(),
            name: cfg.name,
            quality: cfg.quality,
            code_set: lock(&self.code).is_some(),
            state,
            problem,
            sink_id: SINK_ID,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Off,
    Starting,
    OnAir,
    Problem,
}

#[derive(Debug, Serialize)]
pub struct AuracastView {
    /// This build, on this system, can broadcast if the hardware can.
    pub available: bool,
    /// Why not.
    pub unavailable: Option<String>,
    pub enabled: bool,
    pub name: String,
    pub quality: Quality,
    /// Whether listeners need a code. The code itself is never shown.
    pub code_set: bool,
    pub state: Stage,
    /// What is in the way. It goes on trying.
    pub problem: Option<String>,
    pub sink_id: &'static str,
}

/// What `POST /auracast` changes; what is left out stays.
#[derive(Deserialize)]
pub struct AuracastUpdate {
    pub enabled: Option<bool>,
    pub name: Option<String>,
    /// Empty for none: then anyone near can listen.
    pub code: Option<String>,
    pub quality: Option<Quality>,
}

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

/// GET /api/v1/auracast - The Auracast broadcast
pub async fn get_auracast(State(state): State<AppState>) -> Json<AuracastView> {
    Json(state.auracast.view())
}

/// POST /api/v1/auracast - Turn the broadcast on or off, or change it
pub async fn set_auracast(
    State(state): State<AppState>,
    Json(req): Json<AuracastUpdate>,
) -> Result<Json<AuracastView>, ApiError> {
    let bad = |e: String| error(StatusCode::BAD_REQUEST, e);
    let service = state.auracast.clone();
    let _gate = service.gate.lock().await;
    let old = lock(&service.config).clone();
    let old_code = lock(&service.code).clone();
    let new = AuracastConfig {
        enabled: req.enabled.unwrap_or(old.enabled),
        name: req.name.unwrap_or_else(|| old.name.clone()),
        quality: req.quality.unwrap_or(old.quality),
    };
    auracast::check_name(&new.name).map_err(bad)?;
    let code = match req.code {
        Some(code) if code.is_empty() => None,
        Some(code) => {
            auracast::check_code(&code).map_err(bad)?;
            Some(code)
        }
        None => old_code.clone(),
    };
    if let Some(why) = auracast::unavailable().filter(|_| req.enabled == Some(true)) {
        return Err(error(StatusCode::CONFLICT, why));
    }
    if new == old && code == old_code {
        return Ok(Json(service.view()));
    }

    service.set_code(code).map_err(|e| {
        let e = format!("the code could not be saved: {e}");
        error(StatusCode::INTERNAL_SERVER_ERROR, e)
    })?;
    *lock(&service.config) = new.clone();
    let on = new.enabled;
    state.remember(move |c| c.auracast = new).await;
    service.stop(!on);
    if on {
        service.start(true);
    }
    Ok(Json(state.auracast.view()))
}
