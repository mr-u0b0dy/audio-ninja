// SPDX-License-Identifier: Apache-2.0

//! Where the listener sits: the sound of the room centred on another seat
//! than the main one, and seats to come back to.
//!
//! - `GET /api/v1/seats`: the seat in use, the saved ones, and what the seat
//!   changes on each speaker.
//! - `POST /api/v1/seats/current`: sit somewhere.
//! - `POST /api/v1/seats`, `PUT` and `DELETE /api/v1/seats/{id}`: save,
//!   change and remove a seat.
//!
//! Places are in metres from the main seat, which is where the layout's
//! angles and distances are measured from. So a saved seat belongs to the
//! layout it was saved in, and another layout starts at its main seat.
//! What changes at a seat is worked out in [`audio_ninja::seat`].

use std::sync::Mutex;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use audio_ninja::layout::DEFAULT_DISTANCE_M;
use audio_ninja::seat::{Seat, SpeakerChange};
use audio_ninja::SpeakerLayout;

use crate::api::{blocking, error_response, ApiError};
use crate::AppState;

/// Most seats saved at once, in all layouts.
pub const MAX_SAVED: usize = 64;
/// The id of the main seat, which is always there.
pub const MAIN: &str = "main";
/// Longest name, in characters.
const MAX_NAME: usize = 40;
/// A seat this close to a saved one is that one.
const SAME_M: f32 = 0.005;

/// A seat with a name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSeat {
    /// Made from the first name; stays when the seat is renamed.
    pub id: String,
    pub name: String,
    /// The saved layout it belongs to; none for the layout in use while that
    /// is not saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(flatten)]
    pub seat: Seat,
}

/// `[seats]` in the setup file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeatsConfig {
    /// Where the listener sits now.
    #[serde(skip_serializing_if = "is_main")]
    pub current: Seat,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saved: Vec<SavedSeat>,
}

fn is_main(seat: &Seat) -> bool {
    seat.is_main()
}

impl SeatsConfig {
    pub fn is_default(&self) -> bool {
        self.current.is_main() && self.saved.is_empty()
    }

    /// Leave out what makes no sense (an edited file), and say so.
    fn repaired(mut self) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        if let Err(e) = self.current.validate() {
            warnings.push(format!("stored seat ignored: {e}"));
            self.current = Seat::MAIN;
        }
        let mut saved: Vec<SavedSeat> = Vec::new();
        for s in std::mem::take(&mut self.saved) {
            if s.id == MAIN || saved.iter().any(|o| o.id == s.id) {
                warnings.push(format!("stored seat {:?} ignored: its id is taken", s.name));
            } else if let Err(e) = s.seat.validate() {
                warnings.push(format!("stored seat {:?} ignored: {e}", s.name));
            } else {
                saved.push(s);
            }
        }
        self.saved = saved;
        (self, warnings)
    }

    fn new_id(&self, name: &str) -> String {
        // What no letter of can be in an id gets the word itself.
        let base = match name.chars().any(|c| c.is_ascii_alphanumeric()) {
            true => crate::layouts::slug(name),
            false => "seat".into(),
        };
        std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| id != MAIN && id != "current" && self.saved.iter().all(|s| s.id != *id))
            .expect("an endless supply of numbers")
    }

    fn of_layout<'a>(&'a self, layout: Option<&'a str>) -> impl Iterator<Item = &'a SavedSeat> {
        self.saved
            .iter()
            .filter(move |s| s.layout.as_deref() == layout)
    }
}

/// What the daemon knows about seats. Changes happen under the gate of the
/// layouts, whose seats they are.
#[derive(Default)]
pub struct SeatService {
    seats: Mutex<SeatsConfig>,
}

impl SeatService {
    fn get(&self) -> SeatsConfig {
        self.seats.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn set(&self, seats: SeatsConfig) {
        if let Ok(mut s) = self.seats.lock() {
            *s = seats;
        }
    }
}

/// Take over what the setup file holds (at start-up), once the layout is in
/// use. Returns what could not be used.
pub(crate) async fn restore(state: &AppState, cfg: &SeatsConfig) -> Vec<String> {
    let (seats, mut warnings) = cfg.clone().repaired();
    let current = seats.current;
    state.seats.set(seats);
    let audio = state.engine.read().await.audio();
    if let Err((_, Json(e))) = blocking(move || audio.set_seat(current)).await {
        warnings.push(format!("stored seat not applied: {}", e.error));
    }
    warnings
}

/// Sit down at `seats.current`, and remember all of it.
async fn put_in_use(state: &AppState, seats: SeatsConfig) -> Result<(), ApiError> {
    let audio = state.engine.read().await.audio();
    let current = seats.current;
    blocking(move || audio.set_seat(current)).await?;
    state.seats.set(seats.clone());
    state.remember(move |cfg| cfg.seats = seats).await;
    Ok(())
}

/// What happened to the layouts, as far as seats go.
pub(crate) enum LayoutChange<'a> {
    /// The layout in use, saved as `old` or not at all, was saved as `new`.
    Saved { old: Option<&'a str>, new: &'a str },
    /// Another layout came into use. `old` is the one before.
    Switched { old: Option<&'a str> },
    /// A saved layout is gone. One in use stays in use, no longer saved.
    Removed { id: &'a str, in_use: bool },
}

/// Keep seats with their layout. The caller holds the gate of the layouts.
pub(crate) async fn follow_layout(state: &AppState, change: LayoutChange<'_>) {
    let before = state.seats.get();
    let mut seats = before.clone();
    match change {
        LayoutChange::Saved { old: None, new } => {
            for s in seats.saved.iter_mut().filter(|s| s.layout.is_none()) {
                s.layout = Some(new.to_string());
            }
        }
        // A copy under another name: the same room, so the same seats.
        LayoutChange::Saved { old, new } => {
            let copies: Vec<SavedSeat> = before.of_layout(old).cloned().collect();
            for s in copies {
                if seats.saved.len() < MAX_SAVED {
                    let id = seats.new_id(&s.name);
                    let layout = Some(new.to_string());
                    seats.saved.push(SavedSeat { id, layout, ..s });
                }
            }
        }
        LayoutChange::Switched { old } => {
            seats.current = Seat::MAIN;
            if old.is_none() {
                // That layout was never saved, so nobody can come back to it.
                seats.saved.retain(|s| s.layout.is_some());
            }
        }
        LayoutChange::Removed { id, in_use: false } => {
            seats.saved.retain(|s| s.layout.as_deref() != Some(id));
        }
        LayoutChange::Removed { id, in_use: true } => {
            for s in &mut seats.saved {
                s.layout.take_if(|l| l == id);
            }
        }
    }
    if seats == before {
        return;
    }
    if let Err((_, Json(e))) = put_in_use(state, seats).await {
        tracing::warn!("could not change the seat with the layout: {}", e.error);
    }
}

// ===== API =====

#[derive(Serialize)]
pub struct CurrentView {
    #[serde(flatten)]
    seat: Seat,
    /// `main`, the id of a saved seat, or `null` for a place with no name.
    id: Option<String>,
}

#[derive(Serialize)]
pub struct SeatView {
    id: String,
    name: String,
    #[serde(flatten)]
    seat: Seat,
}

#[derive(Serialize)]
pub struct SeatsView {
    /// Whether there is a layout, without which there are no seats.
    available: bool,
    /// False while every speaker is as far away as a preset puts it: then
    /// nobody has said where they really stand.
    distances_set: bool,
    current: CurrentView,
    /// The saved seats of the layout in use.
    saved: Vec<SeatView>,
    /// What the seat in use adds to each speaker's own delay and level.
    speakers: Vec<SpeakerChange>,
}

fn distances_set(layout: &SpeakerLayout) -> bool {
    layout
        .speakers
        .iter()
        .any(|s| s.distance != DEFAULT_DISTANCE_M)
}

pub(crate) async fn view(state: &AppState) -> SeatsView {
    let (snap, layout) = {
        let engine = state.engine.read().await;
        (engine.audio().snapshot(), engine.layout.clone())
    };
    let library = state.layouts.library();
    let seats = state.seats.get();
    let saved: Vec<&SavedSeat> = seats.of_layout(library.active()).collect();
    let here = seats.current;
    let same = |s: Seat| {
        (s.right_m - here.right_m).abs() < SAME_M && (s.front_m - here.front_m).abs() < SAME_M
    };
    let id = match here.is_main() {
        true => Some(MAIN.to_string()),
        false => saved.iter().find(|s| same(s.seat)).map(|s| s.id.clone()),
    };
    let hundredth = |x: f32| (x * 100.0).round() / 100.0 + 0.0;
    SeatsView {
        available: layout.as_ref().is_some_and(|l| !l.speakers.is_empty()),
        distances_set: layout.as_ref().is_some_and(distances_set),
        current: CurrentView { seat: here, id },
        saved: saved
            .into_iter()
            .map(|s| SeatView {
                id: s.id.clone(),
                name: s.name.clone(),
                seat: s.seat,
            })
            .collect(),
        speakers: snap
            .seat
            .changes
            .into_iter()
            .map(|c| SpeakerChange {
                distance_m: hundredth(c.distance_m),
                delay_ms: hundredth(c.delay_ms),
                gain_db: hundredth(c.gain_db),
                ..c
            })
            .collect(),
    }
}

fn bad(msg: impl Into<String>) -> ApiError {
    error_response(StatusCode::BAD_REQUEST, msg.into())
}

fn not_found(id: &str) -> ApiError {
    error_response(
        StatusCode::NOT_FOUND,
        format!("no saved seat {id:?} in this layout"),
    )
}

async fn needs_layout(state: &AppState) -> Result<(), ApiError> {
    let engine = state.engine.read().await;
    match &engine.layout {
        Some(l) if !l.speakers.is_empty() => Ok(()),
        _ => Err(error_response(
            StatusCode::CONFLICT,
            "set a speaker layout first: seats are places between its speakers",
        )),
    }
}

/// A place from a request: both numbers, or neither. Whole centimetres.
fn place(right_m: Option<f32>, front_m: Option<f32>) -> Result<Option<Seat>, ApiError> {
    let centimetres = |x: f32| (x * 100.0).round() / 100.0 + 0.0;
    match (right_m, front_m) {
        (None, None) => Ok(None),
        (Some(right_m), Some(front_m)) => {
            let seat = Seat {
                right_m: centimetres(right_m),
                front_m: centimetres(front_m),
            };
            seat.validate().map_err(bad)?;
            Ok(Some(seat))
        }
        _ => Err(bad("give both right_m and front_m")),
    }
}

fn checked_name(
    seats: &SeatsConfig,
    layout: Option<&str>,
    name: &str,
    own_id: Option<&str>,
) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(bad(format!(
            "a seat's name must be 1 to {MAX_NAME} characters"
        )));
    }
    let taken = |s: &SavedSeat| {
        s.name.to_lowercase() == name.to_lowercase() && Some(s.id.as_str()) != own_id
    };
    if seats.of_layout(layout).any(taken) {
        return Err(error_response(
            StatusCode::CONFLICT,
            format!("there is a seat called {name:?} already"),
        ));
    }
    Ok(name.to_string())
}

/// GET /api/v1/seats
pub async fn get_seats(State(state): State<AppState>) -> Json<SeatsView> {
    Json(view(&state).await)
}

/// `POST /seats/current` body: a saved seat or `main`, or a place.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SitRequest {
    id: Option<String>,
    right_m: Option<f32>,
    front_m: Option<f32>,
}

/// POST /api/v1/seats/current - Centre the sound on a seat
///
/// While audio plays, delays and levels fade over within a twentieth of a
/// second.
pub async fn sit(
    State(state): State<AppState>,
    Json(req): Json<SitRequest>,
) -> Result<Json<SeatsView>, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    needs_layout(&state).await?;
    let library = state.layouts.library();
    let mut seats = state.seats.get();
    seats.current = match (req.id, place(req.right_m, req.front_m)?) {
        (Some(id), None) if id == MAIN => Seat::MAIN,
        (Some(id), None) => {
            let mut saved = seats.of_layout(library.active());
            saved
                .find(|s| s.id == id)
                .map(|s| s.seat)
                .ok_or_else(|| not_found(&id))?
        }
        (None, Some(seat)) => seat,
        _ => return Err(bad("give either id, or right_m and front_m")),
    };
    put_in_use(&state, seats).await?;
    Ok(Json(view(&state).await))
}

/// `POST /seats` and `PUT /seats/{id}` body.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatRequest {
    name: Option<String>,
    right_m: Option<f32>,
    front_m: Option<f32>,
}

/// POST /api/v1/seats - Save a seat
///
/// Without a place it saves the one in use.
pub async fn create(
    State(state): State<AppState>,
    Json(req): Json<SeatRequest>,
) -> Result<(StatusCode, Json<SeatsView>), ApiError> {
    let _gate = state.layouts.gate.lock().await;
    needs_layout(&state).await?;
    let library = state.layouts.library();
    let layout = library.active();
    let mut seats = state.seats.get();
    let name = req.name.ok_or_else(|| bad("a seat needs a name"))?;
    let name = checked_name(&seats, layout, &name, None)?;
    let seat = place(req.right_m, req.front_m)?.unwrap_or(seats.current);
    if seat.is_main() {
        return Err(bad("that is the main seat, which is always there"));
    }
    if seats.saved.len() >= MAX_SAVED {
        return Err(error_response(
            StatusCode::CONFLICT,
            format!("{MAX_SAVED} seats are saved already; remove one first"),
        ));
    }
    seats.saved.push(SavedSeat {
        id: seats.new_id(&name),
        name,
        layout: layout.map(str::to_string),
        seat,
    });
    put_in_use(&state, seats).await?;
    Ok((StatusCode::CREATED, Json(view(&state).await)))
}

/// PUT /api/v1/seats/{id} - Rename or move a saved seat
///
/// Whoever sits there moves with it.
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SeatRequest>,
) -> Result<Json<SeatsView>, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    let library = state.layouts.library();
    let layout = library.active();
    let mut seats = state.seats.get();
    let old = seats
        .of_layout(layout)
        .find(|s| s.id == id)
        .cloned()
        .ok_or_else(|| not_found(&id))?;
    let name = match &req.name {
        Some(name) => checked_name(&seats, layout, name, Some(&id))?,
        None => old.name.clone(),
    };
    let seat = place(req.right_m, req.front_m)?.unwrap_or(old.seat);
    if seat.is_main() {
        return Err(bad("that is the main seat, which is always there"));
    }
    if seats.current == old.seat {
        seats.current = seat;
    }
    if let Some(s) = seats.saved.iter_mut().find(|s| s.id == id) {
        (s.name, s.seat) = (name, seat);
    }
    put_in_use(&state, seats).await?;
    Ok(Json(view(&state).await))
}

/// DELETE /api/v1/seats/{id}
///
/// The sound stays centred where it is.
pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    let library = state.layouts.library();
    let mut seats = state.seats.get();
    if !seats.of_layout(library.active()).any(|s| s.id == id) {
        return Err(not_found(&id));
    }
    seats.saved.retain(|s| s.id != id);
    put_in_use(&state, seats).await?;
    Ok(StatusCode::NO_CONTENT)
}
