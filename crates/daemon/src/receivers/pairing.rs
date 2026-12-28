// SPDX-License-Identifier: Apache-2.0

//! Pairing the servers that play to a receiver, so that not every device on
//! the network can. Only the Sendspin receiver pairs.
//!
//! - `GET /api/v1/receivers/{id}/pairing/token`: the receiver's token.
//! - `POST /api/v1/receivers/{id}/pairing`: accept pairing for five
//!   minutes, or stop; let servers that are not paired play, or not.
//! - `DELETE /api/v1/receivers/{id}/pairing/{server}`: forget a server.
//!
//! How it stands, with the code to type into the server, is in the
//! receiver itself ([`super::ReceiverView::pairing`]) and its events.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{error, lock, one, ApiError, Receiver, ReceiverView};
use crate::AppState;

/// How the pairing of a receiver stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PairingView {
    /// Whether servers that are not paired may play.
    pub unpaired_access: bool,
    /// It accepts pairing now.
    pub open: bool,
    /// The six digits to type into the server that asked for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// How often a wrong code was typed.
    pub wrong_codes: u32,
    /// A server that asked to pair while it was not open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
    /// The server paired last, until it opens again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub just_paired: Option<String>,
    /// The paired servers, while the receiver runs.
    pub servers: Vec<PairedServer>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairedServer {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

/// What a receiver that pairs can do. All but the view need it to run.
pub trait Pairs: Send + Sync {
    /// Everything but `unpaired_access`, which is a setting.
    fn view(&self) -> PairingView;
    /// Accept pairing for a while, or stop. `None` while it does not run.
    fn open(&self, open: bool) -> Option<()>;
    fn set_unpaired_access(&self, allowed: bool);
    /// The secret with which any server can pair at any time.
    fn token(&self) -> Option<Result<String, String>>;
    /// Whether `server` was paired.
    fn forget(&self, server: &str) -> Option<Result<bool, String>>;
}

const OFF: &str = "turn the receiver on first";

fn found<'a>(r: &'a dyn Receiver) -> Result<&'a dyn Pairs, ApiError> {
    r.pairs().ok_or_else(|| {
        let e = format!("{} has no pairing", r.label());
        error(StatusCode::NOT_FOUND, e)
    })
}

fn receiver(state: &AppState, id: &str) -> Result<std::sync::Arc<dyn Receiver>, ApiError> {
    let r = state.receivers.find(id).cloned();
    r.ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no receiver {id}")))
}

/// GET /api/v1/receivers/{id}/pairing/token
pub async fn token(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let r = receiver(&state, &id)?;
    let token = found(&*r)?
        .token()
        .ok_or_else(|| error(StatusCode::CONFLICT, OFF))?
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({ "token": token })))
}

#[derive(Deserialize)]
pub struct PairingUpdate {
    pub open: Option<bool>,
    pub unpaired_access: Option<bool>,
}

/// POST /api/v1/receivers/{id}/pairing
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PairingUpdate>,
) -> Result<Json<ReceiverView>, ApiError> {
    let hub = state.receivers.clone();
    let r = receiver(&state, &id)?;
    let pairs = found(&*r)?;
    if let Some(open) = req.open {
        if pairs.open(open).is_none() && open {
            return Err(error(StatusCode::CONFLICT, OFF));
        }
    }
    if let Some(allowed) = req.unpaired_access {
        let _changing = hub.changing.lock().await;
        // As it is unless said otherwise.
        let kept = (!allowed).then_some(false);
        lock(&hub.config)
            .each
            .entry(id.clone())
            .or_default()
            .unpaired_access = kept;
        pairs.set_unpaired_access(allowed);
        let key = id.clone();
        state
            .remember(move |c| c.receivers.each.entry(key).or_default().unpaired_access = kept)
            .await;
    }
    state.events.nudge();
    one(&state, &id).await
}

/// DELETE /api/v1/receivers/{id}/pairing/{server}
pub async fn forget(
    State(state): State<AppState>,
    Path((id, server)): Path<(String, String)>,
) -> Result<Json<ReceiverView>, ApiError> {
    let r = receiver(&state, &id)?;
    let was = found(&*r)?
        .forget(&server)
        .ok_or_else(|| error(StatusCode::CONFLICT, OFF))?
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !was {
        return Err(error(StatusCode::NOT_FOUND, "no such paired server"));
    }
    state.events.nudge();
    one(&state, &id).await
}
