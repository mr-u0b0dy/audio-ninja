// SPDX-License-Identifier: Apache-2.0

//! Bass management: which speakers are small, their crossovers and the LFE
//! gain.
//!
//! - `GET /api/v1/bass`: the settings, per speaker, and what plays the bass.
//! - `POST /api/v1/bass`: change some of them; the others stay.
//!
//! Settings go by speaker id, as wiring does, so they hold for that speaker
//! in every layout. A subwoofer's level and delay are its route's trim and
//! delay ([`crate::api::set_routing`]), which calibration fills in.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use audio_ninja::bass::{SpeakerBass, SpeakerSize};
use audio_ninja::meter::ChannelLevels;
use audio_ninja::SpeakerDescriptor;

use crate::api::{blocking, error_response, ApiError};
use crate::AppState;

/// A main speaker of the layout in use.
#[derive(Serialize)]
pub struct SpeakerView {
    id: String,
    name: String,
    size: SpeakerSize,
    crossover_hz: f32,
    /// Its bass goes elsewhere right now.
    crossed_over: bool,
}

#[derive(Serialize)]
pub struct SubwooferView {
    id: String,
    name: String,
    /// Its route's trim and delay; `null` while it is not wired by hand.
    level_db: Option<f32>,
    delay_ms: Option<f32>,
    /// `null` while nothing is metered.
    levels: Option<ChannelLevels>,
}

#[derive(Serialize)]
pub struct BassView {
    lfe_gain_db: f32,
    speakers: Vec<SpeakerView>,
    subwoofers: Vec<SubwooferView>,
    /// Speakers that play the LFE and the small speakers' bass right now.
    plays_on: Vec<String>,
    /// Settings of speakers that are only in other layouts.
    other_speakers: Vec<SpeakerBass>,
}

/// GET /api/v1/bass
pub async fn get_bass(State(state): State<AppState>) -> Json<BassView> {
    let (snap, layout) = {
        let engine = state.engine.read().await;
        (engine.audio().snapshot(), engine.layout.clone())
    };
    let room = layout.map(|l| l.speakers).unwrap_or_default();
    let settings = snap.bass.settings;
    let (subs, mains): (Vec<_>, Vec<_>) = room.iter().partition(|s| s.is_subwoofer());
    Json(BassView {
        lfe_gain_db: settings.lfe_gain_db,
        speakers: mains
            .iter()
            .map(|s| {
                let bass = settings.speaker(&s.id);
                SpeakerView {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    size: bass.size,
                    crossover_hz: bass.crossover_hz,
                    crossed_over: snap.bass.crossed_over.contains(&s.id),
                }
            })
            .collect(),
        subwoofers: subs
            .iter()
            .map(|s| {
                let route = snap.routes.iter().find(|r| r.speaker_id == s.id);
                SubwooferView {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    level_db: route.map(|r| r.trim_db),
                    delay_ms: route.map(|r| r.delay_ms),
                    levels: snap
                        .speaker_levels
                        .iter()
                        .find(|l| l.speaker_id == s.id)
                        .map(|l| l.levels),
                }
            })
            .collect(),
        plays_on: snap.bass.plays_on,
        other_speakers: settings
            .speakers
            .into_iter()
            .filter(|b| !room.iter().any(|s| s.id == b.speaker_id))
            .collect(),
    })
}

/// `POST /bass` body: what is left out stays.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BassRequest {
    lfe_gain_db: Option<f32>,
    #[serde(default)]
    speakers: Vec<SpeakerRequest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeakerRequest {
    id: String,
    size: Option<SpeakerSize>,
    crossover_hz: Option<f32>,
}

/// POST /api/v1/bass
pub async fn set_bass(
    State(state): State<AppState>,
    Json(req): Json<BassRequest>,
) -> Result<Json<BassView>, ApiError> {
    let bad = |msg: String| error_response(StatusCode::BAD_REQUEST, msg);
    // One change at a time, and none while the layout changes.
    let _gate = state.layouts.gate.lock().await;
    let (audio, room) = {
        let engine = state.engine.read().await;
        let room = engine.layout.clone().map(|l| l.speakers);
        (engine.audio(), room.unwrap_or_default())
    };
    let library = state.layouts.library();
    let find = |id: &str| -> Option<&SpeakerDescriptor> {
        let saved = library.layouts().flat_map(|l| &l.speakers);
        room.iter().chain(saved).find(|s| s.id == id)
    };

    let mut settings = audio.snapshot().bass.settings;
    if let Some(gain) = req.lfe_gain_db {
        settings.lfe_gain_db = gain;
    }
    for change in req.speakers {
        let speaker = find(&change.id).ok_or_else(|| {
            bad(format!(
                "speaker {} is not in the layout, nor in a saved one",
                change.id
            ))
        })?;
        if speaker.is_subwoofer() {
            return Err(bad(format!(
                "{} is a subwoofer: size and crossover are for the other speakers; its level and \
                 delay are its route's trim_db and delay_ms",
                change.id
            )));
        }
        let mut bass = settings.speaker(&change.id);
        bass.size = change.size.unwrap_or(bass.size);
        bass.crossover_hz = change.crossover_hz.unwrap_or(bass.crossover_hz);
        settings.set_speaker(bass);
    }
    settings.validate().map_err(bad)?;

    let to_set = settings.clone();
    blocking(move || audio.set_bass(to_set)).await?;
    state.remember(move |cfg| cfg.bass = settings).await;
    Ok(get_bass(State(state.clone())).await)
}
