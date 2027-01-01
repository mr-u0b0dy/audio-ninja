// SPDX-License-Identifier: Apache-2.0

//! Whose ears headphones play for.
//!
//! - `GET /api/v1/processing/ears`: what is known of the ears that are
//!   included, and of the person's own.
//! - `POST /api/v1/processing/ears?name=`: load ears of one's own from a SOFA
//!   file, which is the body, and use them.
//! - `DELETE /api/v1/processing/ears`: forget them.
//!
//! Which ones are used is a processing setting (`ears`). Of the SOFA file only
//! what playing needs is kept, in a file next to the setup file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use audio_ninja::hrtf::{About, Ears, Head};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, MethodRouter};
use serde::{Deserialize, Serialize};

use crate::api::{error_response, ApiError};
use crate::AppState;

/// The own ears' file, next to the setup file.
pub const FILE: &str = "own.ears";
/// Largest SOFA file. Most have 1 to 20 MB, and a few 40.
pub const MAX_SOFA_MB: usize = 64;

/// `ears` in the processing settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EarsSetting {
    /// The measured ears that are included.
    #[default]
    Measured,
    /// The ones that were loaded.
    Own,
    /// None: a formula for a head like a ball.
    Model,
}

impl EarsSetting {
    /// The head to play for. Own ears that aren't there are the included ones.
    pub fn head(self, own: Option<&Arc<Ears>>) -> Head {
        match (self, own) {
            (Self::Model, _) => Head::Sphere,
            (Self::Own, Some(own)) => Head::Measured(own.clone()),
            (Self::Own, None) | (Self::Measured, _) => Head::standard(),
        }
    }
}

/// What `GET /processing/ears` answers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EarsView {
    pub measured: About,
    /// The person's own, if any were loaded.
    pub own: Option<About>,
}

/// The ears that were loaded.
#[derive(Default)]
pub struct EarsService {
    /// `None` when nothing is saved.
    file: Option<PathBuf>,
    own: Mutex<Option<Arc<Ears>>>,
    /// Held while they change.
    gate: tokio::sync::Mutex<()>,
}

impl EarsService {
    /// Keep them next to the setup file at `setup`.
    pub fn saved_with(setup: &Path) -> Self {
        Self {
            file: Some(setup.with_file_name(FILE)),
            ..Self::default()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Arc<Ears>>> {
        self.own.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn own(&self) -> Option<Arc<Ears>> {
        self.lock().clone()
    }

    /// Read the saved ones.
    pub fn restore(&self) -> Result<(), String> {
        let Some(path) = &self.file else {
            return Ok(());
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("your own ears could not be read: {e}")),
        };
        let ears = Ears::from_bytes(&bytes).ok_or_else(|| {
            format!(
                "the file of your own ears ({}) is damaged; load the SOFA file again",
                path.display()
            )
        })?;
        *self.lock() = Some(Arc::new(ears));
        Ok(())
    }

    /// Keep `ears`, or forget what was kept.
    fn keep(&self, ears: Option<Arc<Ears>>) -> std::io::Result<()> {
        if let Some(path) = &self.file {
            match &ears {
                Some(ears) => {
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    // Whole or not at all.
                    let tmp = path.with_extension("ears.tmp");
                    std::fs::write(&tmp, ears.to_bytes())?;
                    std::fs::rename(&tmp, path)?;
                }
                None => match std::fs::remove_file(path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                },
            }
        }
        *self.lock() = ears;
        Ok(())
    }

    pub fn view(&self) -> EarsView {
        EarsView {
            measured: Ears::standard().about().clone(),
            own: self.lock().as_ref().map(|e| e.about().clone()),
        }
    }
}

#[derive(Deserialize)]
pub struct LoadQuery {
    /// What the file is called: for one that doesn't say what it is.
    #[serde(default)]
    name: String,
}

/// The routes of `/api/v1/processing/ears`.
pub fn route() -> MethodRouter<AppState> {
    get(view)
        .post(load)
        .delete(forget)
        .layer(DefaultBodyLimit::max(MAX_SOFA_MB << 20))
}

async fn view(State(state): State<AppState>) -> Json<EarsView> {
    Json(state.ears.view())
}

/// Use `setting` from now on.
async fn switch(state: &AppState, setting: EarsSetting) {
    let audio = state.engine.read().await.audio();
    let mut cfg = audio.snapshot().processing;
    cfg.ears = setting;
    audio.set_processing(cfg.clone());
    state.remember(move |c| c.processing = cfg).await;
}

async fn load(
    State(state): State<AppState>,
    Query(q): Query<LoadQuery>,
    body: Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<Json<EarsView>, ApiError> {
    let body = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("the file is larger than {MAX_SOFA_MB} MB"),
        ),
        code => error_response(code, e.body_text()),
    })?;
    // One at a time: a large one takes a lot of memory.
    let _gate = state.ears.gate.lock().await;
    let ears = tokio::task::spawn_blocking(move || {
        let ears = Ears::from_sofa(&body)?;
        let about = ears.about();
        let unnamed = about.name.is_empty() || about.name.to_lowercase().starts_with("untitled");
        let file = crate::ears::tidy(&q.name);
        Ok(if unnamed && !file.is_empty() {
            let license = about.license.clone();
            ears.named(&file, &license)
        } else {
            ears
        })
    })
    .await
    .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e: audio_ninja::hrtf::SofaError| {
        error_response(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
    })?;
    change(&state, Some(Arc::new(ears))).await?;
    switch(&state, EarsSetting::Own).await;
    Ok(Json(state.ears.view()))
}

async fn forget(State(state): State<AppState>) -> Result<Json<EarsView>, ApiError> {
    let _gate = state.ears.gate.lock().await;
    let audio = state.engine.read().await.audio();
    if audio.snapshot().processing.ears == EarsSetting::Own {
        switch(&state, EarsSetting::Measured).await;
    }
    change(&state, None).await?;
    state.events.nudge();
    Ok(Json(state.ears.view()))
}

async fn change(state: &AppState, ears: Option<Arc<Ears>>) -> Result<(), ApiError> {
    let (service, kept) = (state.ears.clone(), ears.clone());
    tokio::task::spawn_blocking(move || service.keep(kept))
        .await
        .map_err(std::io::Error::other)
        .and_then(|r| r)
        .map_err(|e| {
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("your own ears could not be saved: {e}"),
            )
        })?;
    state.engine.read().await.audio().set_own_ears(ears);
    Ok(())
}

/// A file's name, fit to be shown, without its ending.
fn tidy(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    let name = name.trim();
    let end = name
        .len()
        .checked_sub(5)
        .filter(|n| name.is_char_boundary(*n));
    match end {
        Some(n) if name[n..].eq_ignore_ascii_case(".sofa") => name[..n].to_string(),
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_names_of_files() {
        assert_eq!(tidy(" My ears.SOFA "), "My ears");
        assert_eq!(tidy("a\u{7}b\n"), "ab");
        assert_eq!(tidy("été"), "été");
        assert_eq!(tidy(".sofa"), "");
        assert_eq!(tidy(&"x".repeat(500)).len(), 80);
    }

    #[test]
    fn test_own_ears_that_are_gone_are_the_included_ones() {
        assert_eq!(EarsSetting::Own.head(None), Head::standard());
        assert_eq!(EarsSetting::Model.head(None), Head::Sphere);
        let own = Arc::new((*Ears::standard()).clone());
        let head = EarsSetting::Own.head(Some(&own));
        assert!(head == Head::Measured(own.clone()) && head != Head::standard());
        assert_eq!(EarsSetting::Measured.head(Some(&own)), Head::standard());
    }
}
