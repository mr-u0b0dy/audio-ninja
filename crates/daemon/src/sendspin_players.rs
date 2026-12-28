// SPDX-License-Identifier: Apache-2.0

//! The players of the Sendspin server, to pair them. (They are routed to
//! like any other output, as `sendspin:<id>`.)
//!
//! - `GET /api/v1/sendspin/players`: the players, and how pairing goes.
//! - `POST /api/v1/sendspin/players/{id}/pairing`: pair one with its token,
//!   or ask it for a code and then give that.
//! - `DELETE /api/v1/sendspin/players/{id}/pairing`: stop pairing it.
//! - `DELETE /api/v1/sendspin/players/{id}`: give up its pairing.

use std::sync::Arc;

use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use audio_ninja::sink::sendspin::{self, pairs::Progress, PlayerInfo, SendspinServer};

type ApiError = (StatusCode, Json<Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

#[derive(Debug, Serialize)]
pub struct PlayersView {
    /// Whether the daemon runs a Sendspin server.
    pub enabled: bool,
    pub players: Vec<PlayerView>,
}

#[derive(Debug, Serialize)]
pub struct PlayerView {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
    /// It does not know its pairing any more: it has to be paired again.
    pub forgot: bool,
    /// It also plays for servers that are not paired.
    pub unpaired_access: bool,
    /// It can be paired with a code that it shows or that is printed on it.
    pub takes_code: bool,
    pub takes_token: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairing: Option<PairingView>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PairingView {
    /// For the player to answer, or for someone to do what it says there.
    Waiting {
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    EnterCode {
        digits: usize,
        /// Made for this occasion: the player shows or speaks it now.
        dynamic: bool,
        wrong_codes: u32,
    },
    Checking,
    Failed {
        reason: String,
    },
}

impl From<PlayerInfo> for PlayerView {
    fn from(p: PlayerInfo) -> Self {
        Self {
            takes_code: p.methods.code().is_some(),
            takes_token: p.methods.token,
            pairing: p.pairing.map(|p| match p {
                Progress::Waiting { message } => PairingView::Waiting { message },
                Progress::EnterCode {
                    digits,
                    dynamic,
                    wrong_codes,
                } => PairingView::EnterCode {
                    digits,
                    dynamic,
                    wrong_codes,
                },
                Progress::Checking => PairingView::Checking,
                Progress::Failed(reason) => PairingView::Failed { reason },
            }),
            id: p.id,
            name: p.name,
            connected: p.connected,
            paired: p.paired,
            forgot: p.forgot,
            unpaired_access: p.unpaired_access,
        }
    }
}

fn server() -> Result<&'static Arc<SendspinServer>, ApiError> {
    sendspin::installed().ok_or_else(|| {
        let e = "the Sendspin server is off: start the daemon with --sendspin-port";
        error(StatusCode::CONFLICT, e)
    })
}

/// GET /api/v1/sendspin/players
pub async fn list() -> Json<PlayersView> {
    let infos = sendspin::installed().map(|s| s.player_infos());
    Json(PlayersView {
        enabled: infos.is_some(),
        players: infos.into_iter().flatten().map(Into::into).collect(),
    })
}

#[derive(Default, Deserialize)]
pub struct PairRequest {
    /// The player's token.
    pub token: Option<String>,
    /// The code it asked for.
    pub code: Option<String>,
}

fn one(server: &SendspinServer, id: &str) -> Result<Json<PlayerView>, ApiError> {
    let mut all = server.player_infos().into_iter();
    all.find(|p| p.id == id)
        .map(|p| Json(p.into()))
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "no such Sendspin player"))
}

/// POST /api/v1/sendspin/players/{id}/pairing
pub async fn pair(
    Path(id): Path<String>,
    Json(req): Json<PairRequest>,
) -> Result<Json<PlayerView>, ApiError> {
    let server = server()?;
    let _ = one(server, &id)?;
    match (&req.token, &req.code) {
        (Some(_), Some(_)) => Err("give a token or a code, not both".to_string()),
        (None, Some(code)) => server.enter_code(&id, code),
        (token, None) => server.start_pairing(&id, token.as_deref()),
    }
    .map_err(|e| error(StatusCode::CONFLICT, e))?;
    one(server, &id)
}

/// DELETE /api/v1/sendspin/players/{id}/pairing
pub async fn cancel(Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    server()?.cancel_pairing(&id);
    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /api/v1/sendspin/players/{id}
pub async fn unpair(Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    match server()?.unpair(&id) {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err(error(StatusCode::NOT_FOUND, "that player is not paired")),
        Err(e) => Err(error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}
