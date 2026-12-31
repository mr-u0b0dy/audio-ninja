// SPDX-License-Identifier: Apache-2.0

//! Where the speakers stand, measured with the calibration's microphone.
//!
//! A finished calibration has heard every speaker from the seat. With one
//! distance measured by tape, that gives the distances of the others; two
//! more runs, with the microphone beside the seat and in front of it, give
//! the directions ([`audio_ninja::placement`] has the how and why).
//!
//! - `GET /api/v1/placement`: what is measured, and what it suggests.
//! - `POST /api/v1/placement/measure`: listen from one more place.
//! - `POST /api/v1/placement/cancel`: stop that.
//! - `POST /api/v1/placement/known`: the distance measured by tape.
//! - `POST /api/v1/placement/apply`: move speakers in the layout to where
//!   they were found. Nothing else here changes the layout.
//! - `POST /api/v1/placement/undo`: move them back.
//!
//! Only speakers on one output of this computer can be compared: every other
//! output has a delay of its own, which a microphone can't tell from
//! distance. The others, and subwoofers, are named with the reason.

use std::sync::{Arc, Mutex, MutexGuard};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use audio_ninja::placement::{
    directions, distances, Directions, Expected, Listening, FARTHEST_M, NEAREST_M,
};
use audio_ninja::sink::is_local;
use audio_ninja::SpeakerLayout;

use crate::api::{error_response, ApiError, LayoutView};
use crate::audio_engine::PlayState;
use crate::calibrate::{
    CalibrationPhase, CalibrationRequest, CalibrationService, CalibrationStatus, RecorderFactory,
    StartError, TimedSpeaker, Timing,
};
use crate::AppState;

/// How far from the seat the microphone goes, in metres.
const DEFAULT_STEP_M: f64 = 0.5;
const STEP_M: (f64, f64) = (0.3, 1.0);

/// Where the microphone is, for somebody at the seat facing the front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicPlace {
    Seat,
    Right,
    Front,
    Left,
    Back,
}

impl MicPlace {
    /// Metres to the right of the seat, and in front of it.
    fn at(self, step: f64) -> (f64, f64) {
        match self {
            Self::Seat => (0.0, 0.0),
            Self::Right => (step, 0.0),
            Self::Front => (0.0, step),
            Self::Left => (-step, 0.0),
            Self::Back => (0.0, -step),
        }
    }
}

/// A distance measured by tape, from the microphone at the seat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Known {
    pub speaker_id: String,
    pub distance_m: f64,
}

/// What was heard from one place.
#[derive(Clone, Debug)]
struct Heard {
    place: MicPlace,
    at: (f64, f64),
    speakers: Vec<TimedSpeaker>,
}

#[derive(Default)]
struct Inner {
    /// The calibration that all of this continues.
    calibration: u64,
    heard: Vec<Heard>,
    known: Option<Known>,
    /// Where the latest run listens from.
    place: Option<MicPlace>,
    /// That run, while it isn't taken in: its number, and the place in metres.
    pending: Option<(u64, (f64, f64))>,
    /// The layout after [`apply`], and as it was before.
    undo: Option<(SpeakerLayout, SpeakerLayout)>,
    /// Counts what changes the answer.
    changes: u64,
    solved: Option<(Question, Found)>,
}

/// What an answer was worked out for.
#[derive(Clone, Debug, PartialEq)]
struct Question {
    changes: u64,
    layout: SpeakerLayout,
}

pub struct PlacementService {
    listener: Arc<CalibrationService>,
    inner: Mutex<Inner>,
}

/// Where one speaker of the layout stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SpeakerPlace {
    pub speaker_id: String,
    pub distance_m: Option<f64>,
    /// Estimated, in degrees to the right of the front.
    pub azimuth: Option<f64>,
    /// The estimate is this many degrees off, give or take.
    pub azimuth_within: Option<f64>,
    /// Why it can't be found, or not all of it.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct Found {
    speakers: Vec<SpeakerPlace>,
    problem: Option<String>,
    notes: Vec<String>,
}

/// What `GET /placement` returns.
#[derive(Clone, Debug, Serialize)]
pub struct PlacementView {
    /// The latest run from another place, without `results`.
    pub run: CalibrationStatus,
    /// Where the microphone is, or was, in that run.
    pub place: Option<MicPlace>,
    /// The output whose speakers can be found; `null` before a calibration.
    pub output: Option<String>,
    /// Those speakers.
    pub compared: Vec<String>,
    /// Where the microphone has listened from.
    pub places: Vec<MicPlace>,
    pub known: Option<Known>,
    /// All speakers of the layout, in its order.
    pub speakers: Vec<SpeakerPlace>,
    /// Why there are no directions, though enough was measured.
    pub problem: Option<String>,
    /// What to know before using the directions.
    pub notes: Vec<String>,
    /// The layout is as [`apply`] left it.
    pub can_undo: bool,
}

/// The speakers that can be compared, all on one output.
struct Group {
    output: String,
    ids: Vec<String>,
}

impl Group {
    /// The output of this computer with the most full-range speakers.
    fn of(timing: &Timing, layout: &SpeakerLayout) -> Option<Self> {
        let mut groups: Vec<Group> = Vec::new();
        for s in &timing.speakers {
            let Some((output, _)) = &s.wire else { continue };
            if s.is_lfe || !is_local(output) || layout.by_id(&s.id).is_none() {
                continue;
            }
            match groups.iter_mut().find(|g| g.output == *output) {
                Some(g) => g.ids.push(s.id.clone()),
                None => groups.push(Group {
                    output: output.clone(),
                    ids: vec![s.id.clone()],
                }),
            }
        }
        let most = groups.iter().map(|g| g.ids.len()).max()?;
        groups.into_iter().find(|g| g.ids.len() == most)
    }
}

impl PlacementService {
    pub fn new(recorder: RecorderFactory) -> Self {
        Self {
            listener: Arc::new(CalibrationService::new(recorder)),
            inner: Mutex::new(Inner::default()),
        }
    }

    pub fn running(&self) -> bool {
        self.listener.status().running
    }

    /// The state, with a run that has ended taken in, and without what a
    /// newer calibration has made old; and the status of the latest run.
    fn lock(&self, calibration: &CalibrationStatus) -> (MutexGuard<'_, Inner>, CalibrationStatus) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.calibration != calibration.run {
            *inner = Inner {
                calibration: calibration.run,
                undo: inner.undo.take(),
                changes: inner.changes + 1,
                ..Default::default()
            };
        }
        let mut status = self.listener.status();
        let ended = !status.running || inner.pending.is_none_or(|(run, _)| run != status.run);
        let pending = if ended { inner.pending.take() } else { None };
        if let (Some((run, at)), Some(place)) = (pending, inner.place) {
            if run == status.run && status.state == CalibrationPhase::Done {
                if let Some(timing) = status.timing.take() {
                    if place == MicPlace::Seat {
                        // The others were measured from the old one.
                        inner.heard.clear();
                    }
                    inner.heard.retain(|h| h.place != place);
                    inner.heard.push(Heard {
                        place,
                        at,
                        speakers: timing.speakers,
                    });
                    inner.changes += 1;
                }
            }
        }
        // It was for an older calibration.
        if inner.place.is_none() {
            status = CalibrationStatus::default();
        }
        (inner, status)
    }
}

impl Inner {
    /// What was heard at the seat: in a run of its own, or by the
    /// calibration, if all its speakers were on one output.
    fn seat<'a>(&'a self, timing: &'a Timing) -> Option<&'a [TimedSpeaker]> {
        let own = self.heard.iter().find(|h| h.place == MicPlace::Seat);
        match own {
            Some(h) => Some(&h.speakers),
            None => timing.one_output.then_some(&timing.speakers),
        }
    }

    fn places(&self, timing: &Timing) -> Vec<MicPlace> {
        let mut places: Vec<MicPlace> = self.heard.iter().map(|h| h.place).collect();
        if !places.contains(&MicPlace::Seat) && timing.one_output {
            places.insert(0, MicPlace::Seat);
        }
        places
    }

    fn find(&mut self, timing: &Timing, layout: &SpeakerLayout) -> Found {
        let question = Question {
            changes: self.changes,
            layout: layout.clone(),
        };
        if let Some((_, found)) = self.solved.as_ref().filter(|(q, _)| *q == question) {
            return found.clone();
        }
        let found = self.solve(timing, layout);
        self.solved = Some((question, found.clone()));
        found
    }

    fn solve(&self, timing: &Timing, layout: &SpeakerLayout) -> Found {
        let mut found = Found {
            speakers: layout
                .speakers
                .iter()
                .map(|s| SpeakerPlace {
                    speaker_id: s.id.clone(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let group = Group::of(timing, layout);
        let output = group.as_ref().map(|g| g.output.as_str());
        for (place, s) in found.speakers.iter_mut().zip(&layout.speakers) {
            place.problem = why_not(timing, output, s.is_subwoofer(), &s.id).map(Into::into);
        }
        let (Some(group), Some(seat)) = (group, self.seat(timing)) else {
            return found;
        };

        // Heard from everywhere, wired as it was in the calibration.
        let others: Vec<&Heard> = self
            .heard
            .iter()
            .filter(|h| h.place != MicPlace::Seat)
            .collect();
        let wire = |id: &str| by_id(&timing.speakers, id).and_then(|s| s.wire.as_ref());
        let everywhere = |id: &str| {
            std::iter::once(seat)
                .chain(others.iter().map(|h| h.speakers.as_slice()))
                .all(|heard| by_id(heard, id).is_some_and(|s| s.wire.as_ref() == wire(id)))
        };
        let (used, lost): (Vec<String>, Vec<String>) =
            group.ids.into_iter().partition(|id| everywhere(id));
        for id in &lost {
            if let Some(p) = found.place(id) {
                p.problem = Some("its wiring has changed since the calibration".into());
            }
        }
        let arrivals = |heard: &[TimedSpeaker]| -> Vec<f64> {
            used.iter()
                .filter_map(|id| by_id(heard, id).map(|s| s.arrival_s))
                .collect()
        };
        let seat = arrivals(seat);

        let far: Option<Vec<Option<f64>>> = self.known.as_ref().and_then(|known| {
            let i = used.iter().position(|id| *id == known.speaker_id)?;
            Some(distances(&seat, i, known.distance_m))
        });
        for (id, d) in used.iter().zip(far.iter().flatten()) {
            if let Some(p) = found.place(id) {
                p.distance_m = d.map(|d| (d * 100.0).round() / 100.0);
                if d.is_none() {
                    p.problem = Some(
                        "its sound comes at a time that no distance explains: it has a delay of \
                         its own, or the distance measured by tape is wrong"
                            .into(),
                    );
                }
            }
        }

        let beside = |a, b| others.iter().any(|h| h.place == a || h.place == b);
        if !beside(MicPlace::Right, MicPlace::Left) || !beside(MicPlace::Front, MicPlace::Back) {
            return found;
        }
        let expected: Vec<Expected> = used
            .iter()
            .filter_map(|id| layout.by_id(id))
            .map(|s| Expected {
                azimuth_deg: s.azimuth.into(),
                elevation_deg: s.elevation.into(),
            })
            .collect();
        let others: Vec<Listening> = others
            .iter()
            .map(|h| Listening {
                at: h.at,
                arrivals_s: arrivals(&h.speakers),
            })
            .collect();
        let far: Option<Vec<f64>> = far.and_then(|far| far.into_iter().collect());
        match directions(&expected, &seat, &others, far.as_deref()) {
            Ok(to) => found.take_directions(&used, &to),
            Err(e) => found.problem = Some(e.to_string()),
        }
        found
    }
}

impl Found {
    fn place(&mut self, id: &str) -> Option<&mut SpeakerPlace> {
        self.speakers.iter_mut().find(|p| p.speaker_id == id)
    }

    fn take_directions(&mut self, used: &[String], to: &Directions) {
        for (id, d) in used.iter().zip(&to.speakers) {
            let Some(p) = self.place(id) else { continue };
            match d {
                Some(d) => {
                    // 180 and −180 are the same; a layout takes both.
                    p.azimuth = Some(d.azimuth_deg.round() + 0.0);
                    p.azimuth_within = Some(d.within_deg.ceil());
                }
                None => {
                    p.problem.get_or_insert_with(|| {
                        "its direction can't be told: it doesn't fit with the others".into()
                    });
                }
            }
        }
        if to.layout_decided {
            self.notes.push(
                "speakers in front and behind sound alike here, so your layout decided which it is"
                    .into(),
            );
        }
        if !to.checked {
            self.notes.push(
                "with two speakers there is nothing to check the directions against; look at them \
                 before you use them"
                    .into(),
            );
        }
    }
}

fn by_id<'a>(speakers: &'a [TimedSpeaker], id: &str) -> Option<&'a TimedSpeaker> {
    speakers.iter().find(|s| s.id == id)
}

/// Why nothing can be found out about a speaker, when the speakers on
/// `output` are compared.
fn why_not(timing: &Timing, output: Option<&str>, sub: bool, id: &str) -> Option<&'static str> {
    if sub {
        return Some("a subwoofer's sound is too low to time");
    }
    let Some(speaker) = by_id(&timing.speakers, id) else {
        return Some("the calibration left it out");
    };
    match &speaker.wire {
        Some((on, _)) if output == Some(on) => None,
        Some((on, _)) if !is_local(on) => {
            Some("it plays over the network, which adds a delay of its own")
        }
        _ => Some("it plays on another output, which has a delay of its own"),
    }
}

/// What `GET /placement` answers.
pub(crate) async fn current(state: &AppState) -> PlacementView {
    let layout = state.engine.read().await.layout.clone();
    let calibration = state.calibration.status();
    let (mut inner, mut run) = state.placement.lock(&calibration);
    run.results.clear();
    run.measurements = 0;
    let can_undo = inner
        .undo
        .as_ref()
        .is_some_and(|(after, _)| Some(after) == layout.as_ref());
    let mut view = PlacementView {
        place: inner.place,
        run,
        output: None,
        compared: Vec::new(),
        places: Vec::new(),
        known: inner.known.clone(),
        speakers: Vec::new(),
        problem: None,
        notes: Vec::new(),
        can_undo,
    };
    if let (Some(timing), Some(layout)) = (&calibration.timing, &layout) {
        let found = inner.find(timing, layout);
        if let Some(group) = Group::of(timing, layout) {
            view.output = Some(group.output);
            view.compared = group.ids;
        }
        view.places = inner.places(timing);
        view.speakers = found.speakers;
        view.problem = found.problem;
        view.notes = found.notes;
    }
    view
}

/// GET /api/v1/placement
pub async fn view(State(state): State<AppState>) -> Json<PlacementView> {
    Json(current(&state).await)
}

fn conflict(message: impl Into<String>) -> ApiError {
    error_response(StatusCode::CONFLICT, message)
}

fn bad(message: impl Into<String>) -> ApiError {
    error_response(StatusCode::BAD_REQUEST, message)
}

/// The finished calibration and the layout in use.
async fn calibrated(state: &AppState) -> Result<(CalibrationStatus, SpeakerLayout), ApiError> {
    let calibration = state.calibration.status();
    let layout = state.engine.read().await.layout.clone();
    match (&calibration.timing, layout) {
        (Some(_), Some(layout)) => Ok((calibration, layout)),
        _ => Err(conflict(
            "calibrate first: where speakers stand is worked out from that",
        )),
    }
}

/// The speakers that can be compared, and why there are none.
fn group(calibration: &CalibrationStatus, layout: &SpeakerLayout) -> Result<Group, ApiError> {
    calibration
        .timing
        .as_ref()
        .and_then(|t| Group::of(t, layout))
        .ok_or_else(|| {
            conflict("none of the calibrated speakers plays on a wired output of this computer")
        })
}

/// `POST /placement/measure` body.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasureRequest {
    place: MicPlace,
    /// How far from the seat, in metres.
    step_m: Option<f64>,
    /// Sweep level in dBFS, if not as in the calibration.
    level_db: Option<f64>,
}

/// POST /api/v1/placement/measure - Listen with the microphone somewhere else
///
/// Plays the same sweeps as the calibration, on the speakers that can be
/// compared.
pub async fn measure(
    State(state): State<AppState>,
    Json(req): Json<MeasureRequest>,
) -> Result<(StatusCode, Json<PlacementView>), ApiError> {
    let step = req.step_m.unwrap_or(DEFAULT_STEP_M);
    if !(STEP_M.0..=STEP_M.1).contains(&step) {
        return Err(bad(format!("step_m must be {} to {}", STEP_M.0, STEP_M.1)));
    }
    let _gate = state.layouts.gate.lock().await;
    let (calibration, layout) = calibrated(&state).await?;
    let group = group(&calibration, &layout)?;
    if group.ids.len() < 2 && req.place != MicPlace::Seat {
        return Err(conflict(
            audio_ninja::placement::NoDirections::TooFewSpeakers.to_string(),
        ));
    }
    let audio = state.engine.read().await.audio();
    if audio.snapshot().state == PlayState::Playing {
        return Err(conflict("pause or stop playback before measuring"));
    }
    let as_before = calibration.request.clone().unwrap_or_default();
    let request = CalibrationRequest {
        speakers: None,
        level_db: req.level_db.or(as_before.level_db),
        ..as_before
    };
    let at = req.place.at(step);
    let speakers = group.ids.into_iter().map(|id| (id, false)).collect();
    {
        let (mut inner, _) = state.placement.lock(&calibration);
        let listener = &state.placement.listener;
        match listener.start_at(at, audio, speakers, request) {
            Ok(()) => {
                inner.place = Some(req.place);
                inner.pending = Some((listener.status().run, at));
            }
            Err(StartError::Busy) => {
                return Err(conflict("the microphone is listening already"));
            }
            Err(StartError::Invalid(e)) => return Err(bad(e)),
        }
    }
    state.events.nudge();
    Ok((StatusCode::ACCEPTED, Json(current(&state).await)))
}

/// POST /api/v1/placement/cancel
pub async fn cancel(State(state): State<AppState>) -> Result<Json<PlacementView>, ApiError> {
    if !state.placement.listener.cancel() {
        return Err(conflict("nothing is being measured"));
    }
    Ok(Json(current(&state).await))
}

/// POST /api/v1/placement/known - One distance, measured by tape
pub async fn set_known(
    State(state): State<AppState>,
    Json(known): Json<Known>,
) -> Result<Json<PlacementView>, ApiError> {
    if !(NEAREST_M..=FARTHEST_M).contains(&known.distance_m) {
        return Err(bad(format!(
            "distance_m must be {NEAREST_M} to {FARTHEST_M}"
        )));
    }
    let (calibration, layout) = calibrated(&state).await?;
    let group = group(&calibration, &layout)?;
    if !group.ids.contains(&known.speaker_id) {
        return Err(bad(format!(
            "speaker {} is none of those that can be compared: {}",
            known.speaker_id,
            group.ids.join(", ")
        )));
    }
    {
        let (mut inner, _) = state.placement.lock(&calibration);
        inner.known = Some(known);
        inner.changes += 1;
    }
    state.events.nudge();
    Ok(Json(current(&state).await))
}

/// `POST /placement/apply` body.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    /// The speakers to move.
    speakers: Vec<String>,
    /// Use their distances.
    #[serde(default = "yes")]
    distances: bool,
    /// Use their directions, which are estimates.
    #[serde(default = "yes")]
    directions: bool,
}

fn yes() -> bool {
    true
}

/// POST /api/v1/placement/apply - Move speakers to where they were found
pub async fn apply(
    State(state): State<AppState>,
    Json(req): Json<ApplyRequest>,
) -> Result<Json<LayoutView>, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    if state.measuring() {
        return Err(conflict(crate::audio_engine::CALIBRATION_RUNS));
    }
    let (calibration, before) = calibrated(&state).await?;
    let found = match &calibration.timing {
        Some(timing) => state.placement.lock(&calibration).0.find(timing, &before),
        None => Found::default(),
    };
    let mut after = before.clone();
    let mut moved = 0;
    for id in &req.speakers {
        let speaker = after
            .speakers
            .iter_mut()
            .find(|s| s.id == *id)
            .ok_or_else(|| bad(format!("speaker {id} is not in the layout")))?;
        let Some(place) = found.speakers.iter().find(|p| p.speaker_id == *id) else {
            continue;
        };
        let distance = place.distance_m.filter(|_| req.distances);
        let azimuth = place.azimuth.filter(|_| req.directions);
        if let Some(d) = distance {
            speaker.distance = d as f32;
        }
        if let Some(a) = azimuth {
            speaker.azimuth = a as f32;
        }
        moved += usize::from(distance.is_some() || azimuth.is_some());
    }
    if moved == 0 {
        return Err(conflict("nothing was found for these speakers yet"));
    }
    if after != before {
        crate::layouts::move_speakers(&state, after.clone()).await?;
        state.placement.lock(&calibration).0.undo = Some((after.clone(), before));
    }
    state.events.nudge();
    Ok(Json(LayoutView::from(&after)))
}

/// POST /api/v1/placement/undo - The layout as it was before `apply`
pub async fn undo(State(state): State<AppState>) -> Result<Json<LayoutView>, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    if state.measuring() {
        return Err(conflict(crate::audio_engine::CALIBRATION_RUNS));
    }
    let layout = state.engine.read().await.layout.clone();
    let calibration = state.calibration.status();
    let undo = state.placement.lock(&calibration).0.undo.clone();
    let Some((_, before)) = undo.filter(|(after, _)| Some(after) == layout.as_ref()) else {
        return Err(conflict(
            "there is nothing to undo, or the layout has changed since",
        ));
    };
    crate::layouts::move_speakers(&state, before.clone()).await?;
    state.placement.lock(&calibration).0.undo = None;
    state.events.nudge();
    Ok(Json(LayoutView::from(&before)))
}
