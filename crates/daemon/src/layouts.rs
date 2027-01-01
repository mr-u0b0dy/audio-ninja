// SPDX-License-Identifier: Apache-2.0

//! Saved speaker layouts: keep several, switch between them while audio
//! plays, and share them as files.
//!
//! - `GET /api/v1/layouts`: the saved layouts and which one is active.
//! - `POST /api/v1/layouts`: save a layout: a copy of a preset, a list of
//!   speakers, or (with neither) the layout in use.
//! - `GET /api/v1/layouts/presets`: the ready-made layouts, by group.
//! - `GET|PUT|DELETE /api/v1/layouts/{id}`: one saved layout.
//! - `POST /api/v1/layouts/{id}/activate`: play on it.
//! - `GET /api/v1/layouts/{id}/export`, `POST /api/v1/layouts/import`: a
//!   layout as a versioned JSON file ([`LayoutFile`]).
//!
//! `GET /layout` stays the layout in use. A saved layout is *active* while
//! it is that layout; changing the active one applies at once, so the two
//! never differ. `POST /layout` sets a layout that is not saved, and then
//! none is active.
//!
//! Each saved layout remembers how its speakers were wired when it was last
//! in use. Exported files leave the wiring out: it names this computer's
//! outputs.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::extract::{Path, State};
use axum::http::{header, HeaderName, StatusCode};
use axum::response::Json;
use serde::{Deserialize, Serialize};

use audio_ninja::layout::is_valid_id;
use audio_ninja::presets::PresetGroup;
use audio_ninja::router::{validate_routes, Route, SinkSlot};
use audio_ninja::sink::probe_wired;
use audio_ninja::SpeakerLayout;

use crate::api::{
    blocking, check_layout_name, error_response, layout_from_request, ApiError, LayoutRequest,
    LayoutView, SpeakerView,
};
use crate::audio_engine::EngineSnapshot;
use crate::persist::DaemonConfig;
use crate::seats::{follow_layout, LayoutChange};
use crate::AppState;

/// Most layouts kept.
pub const MAX_SAVED: usize = 100;
/// Longest id made from a layout's name.
const MAX_SLUG: usize = 40;
/// Never a layout's id: they are, or may become, paths under `/layouts`.
const RESERVED_IDS: [&str; 4] = ["presets", "import", "export", "active"];

/// `format` of an exported file.
pub const FILE_FORMAT: &str = "audio-ninja-layout";
/// Newest file version this daemon reads, and the one it writes.
pub const FILE_VERSION: u32 = 1;

/// One saved layout, as the setup file keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedLayout {
    /// Made from the first name; stays when the layout is renamed.
    pub id: String,
    pub layout: SpeakerLayout,
    /// Its wiring when it was last in use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<Route>,
}

/// The saved layouts and which one is in use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutLibrary {
    saved: Vec<SavedLayout>,
    active: Option<String>,
}

impl LayoutLibrary {
    /// The library a setup file holds. Ids that repeat or are not valid
    /// (an edited file) are made afresh. `active` counts only while that
    /// layout is the one in use.
    pub fn from_config(cfg: &DaemonConfig) -> Self {
        let mut lib = Self::default();
        for s in &cfg.saved_layouts {
            let id = if usable_id(&s.id) && lib.get(&s.id).is_none() {
                s.id.clone()
            } else {
                lib.new_id(&s.layout.name)
            };
            lib.saved.push(SavedLayout { id, ..s.clone() });
        }
        lib.active = cfg.active_layout.clone().filter(|id| {
            lib.get(id)
                .is_some_and(|s| Some(&s.layout) == cfg.layout.as_ref())
        });
        lib
    }

    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    pub fn get(&self, id: &str) -> Option<&SavedLayout> {
        self.saved.iter().find(|s| s.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut SavedLayout> {
        self.saved.iter_mut().find(|s| s.id == id)
    }

    /// The saved layouts.
    pub fn layouts(&self) -> impl Iterator<Item = &SpeakerLayout> {
        self.saved.iter().map(|s| &s.layout)
    }

    /// A free id made from `name`.
    fn new_id(&self, name: &str) -> String {
        let base = slug(name);
        std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| usable_id(id) && self.get(id).is_none())
            .expect("an endless supply of numbers")
    }

    fn add(&mut self, layout: SpeakerLayout) -> Result<String, String> {
        if self.saved.len() >= MAX_SAVED {
            return Err(format!(
                "{MAX_SAVED} layouts are saved already; delete one first"
            ));
        }
        let id = self.new_id(&layout.name);
        self.saved.push(SavedLayout {
            id: id.clone(),
            layout,
            routes: Vec::new(),
        });
        Ok(id)
    }

    /// The active layout goes out of use, wired like `routes`.
    pub fn leave_active(&mut self, routes: Vec<Route>) {
        if let Some(id) = self.active.take() {
            if let Some(s) = self.get_mut(&id) {
                s.routes = routes;
            }
        }
    }

    /// Write the library into the setup.
    pub fn store(&self, cfg: &mut DaemonConfig) {
        cfg.saved_layouts = self.saved.clone();
        cfg.active_layout = self.active.clone();
    }
}

fn usable_id(id: &str) -> bool {
    is_valid_id(id) && !RESERVED_IDS.contains(&id)
}

/// `Living room (5.1)` → `living-room-5-1`.
pub(crate) fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if out.len() >= MAX_SLUG {
            break;
        }
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "layout".into()
    } else {
        out.into()
    }
}

/// The library, and a gate that lets one layout change run at a time.
#[derive(Default)]
pub struct LayoutService {
    library: Mutex<LayoutLibrary>,
    pub(crate) gate: tokio::sync::Mutex<()>,
}

impl LayoutService {
    pub fn library(&self) -> LayoutLibrary {
        self.library.lock().map(|l| l.clone()).unwrap_or_default()
    }

    pub(crate) fn set(&self, library: LayoutLibrary) {
        if let Ok(mut l) = self.library.lock() {
            *l = library;
        }
    }

    /// Take over what the setup file holds (at start-up).
    pub fn restore(&self, cfg: &DaemonConfig) {
        self.set(LayoutLibrary::from_config(cfg));
    }
}

// ===== Wiring =====

/// The routes the user chose: the stored ones (which include those to
/// outputs that are missing right now), or the engine's without a setup
/// file.
pub(crate) async fn chosen_routes(state: &AppState) -> Vec<Route> {
    match state.config_view() {
        Some(v) => v.config.routes,
        None => state.engine.read().await.audio().snapshot().routes,
    }
}

/// The wiring of `speakers` after a switch: what is wired `now` stays; a
/// speaker that has no route gets its `remembered` one, unless another
/// speaker plays on that channel.
fn merge_routes(speakers: &[String], now: &[Route], remembered: &[Route]) -> Vec<Route> {
    let kept: Vec<&Route> = now
        .iter()
        .filter(|r| speakers.contains(&r.speaker_id))
        .collect();
    let taken = |r: &Route| {
        kept.iter()
            .any(|k| k.sink_id == r.sink_id && k.channel == r.channel)
    };
    speakers
        .iter()
        .filter_map(|id| {
            kept.iter()
                .copied()
                .find(|r| r.speaker_id == *id)
                .or_else(|| remembered.iter().find(|r| r.speaker_id == *id && !taken(r)))
        })
        .cloned()
        .collect()
}

/// The routes among `routes` that can play now: the output exists and has
/// the channel. Open sinks are not probed again (a device in use may not
/// answer). Blocks.
fn playable(routes: &[Route], speakers: &[String], snap: &EngineSnapshot) -> Vec<Route> {
    let mut slots: HashMap<String, Option<SinkSlot>> = HashMap::new();
    routes
        .iter()
        .filter(|r| {
            let open = snap
                .sinks
                .iter()
                .any(|s| s.id == r.sink_id && r.channel < s.channels);
            if open && snap.routes.iter().any(|k| k.sink_id == r.sink_id) {
                return true;
            }
            let slot = slots.entry(r.sink_id.clone()).or_insert_with(|| {
                probe_wired(&r.sink_id).ok().map(|info| SinkSlot {
                    id: r.sink_id.clone(),
                    channels: info.capabilities.max_channels,
                    discrete: info.capabilities.discrete_channels,
                })
            });
            slot.as_ref().is_some_and(|slot| {
                validate_routes(
                    std::slice::from_ref(*r),
                    speakers,
                    std::slice::from_ref(slot),
                )
                .is_ok()
            })
        })
        .cloned()
        .collect()
}

/// How a layout is wired after it came into use.
struct Wiring {
    mode: &'static str,
    needs_wiring: Vec<String>,
}

/// Play on `layout`, keeping the wiring that fits, then remember it and
/// `library`. If the engine refuses, nothing has changed.
async fn put_in_use(
    state: &AppState,
    layout: SpeakerLayout,
    now: Vec<Route>,
    remembered: &[Route],
    library: LayoutLibrary,
) -> Result<Wiring, ApiError> {
    let ids = layout.ids();
    let routes = merge_routes(&ids, &now, remembered);
    let audio = state.engine.read().await.audio();
    let was_manual = !now.is_empty();
    let playing = {
        let (layout, routes, ids) = (layout.clone(), routes.clone(), ids.clone());
        blocking(move || {
            let playing = playable(&routes, &ids, &audio.snapshot());
            audio.switch_layout(&layout, playing.clone())?;
            Ok(playing)
        })
        .await?
    };
    state.engine.write().await.set_layout(layout.clone());
    state.layouts.set(library.clone());
    state
        .remember(move |cfg| {
            cfg.layout = Some(layout);
            cfg.routes = routes;
            library.store(cfg);
        })
        .await;
    // In auto mode the default output plays every speaker. When the old
    // layout was wired by hand and nothing of it fits, say so.
    let needs_wiring = if playing.is_empty() && !was_manual && remembered.is_empty() {
        Vec::new()
    } else {
        ids.into_iter()
            .filter(|id| !playing.iter().any(|r| r.speaker_id == *id))
            .collect()
    };
    Ok(Wiring {
        mode: if playing.is_empty() { "auto" } else { "manual" },
        needs_wiring,
    })
}

/// Change where the speakers of the layout in use stand, and nothing else.
/// If it is a saved one, that changes with it. The caller holds the gate.
pub(crate) async fn move_speakers(state: &AppState, layout: SpeakerLayout) -> Result<(), ApiError> {
    layout
        .validate()
        .map_err(|e| error_response(StatusCode::CONFLICT, e.to_string()))?;
    let mut library = state.layouts.library();
    if let Some(id) = library.active.clone() {
        if let Some(saved) = library.get_mut(&id) {
            saved.layout = layout.clone();
        }
    }
    let now = chosen_routes(state).await;
    put_in_use(state, layout, now, &[], library)
        .await
        .map(|_| ())
}

/// Remember `library` without touching what plays.
async fn keep(state: &AppState, library: LayoutLibrary) {
    state.layouts.set(library.clone());
    state.remember(move |cfg| library.store(cfg)).await;
}

// ===== API =====

fn not_found(id: &str) -> ApiError {
    error_response(StatusCode::NOT_FOUND, format!("no saved layout {id:?}"))
}

/// One preset in `GET /layouts/presets`.
#[derive(Serialize)]
pub struct PresetView {
    id: &'static str,
    name: &'static str,
    /// Other names the `preset` field takes for it.
    aliases: &'static [String],
    groups: &'static [String],
    source: &'static str,
    speakers: Vec<SpeakerView>,
}

#[derive(Serialize)]
pub struct PresetList {
    groups: &'static [PresetGroup],
    presets: Vec<PresetView>,
}

/// GET /api/v1/layouts/presets - The ready-made layouts and their groups
pub async fn list_presets() -> Json<PresetList> {
    let library = audio_ninja::presets::library();
    Json(PresetList {
        groups: &library.groups,
        presets: library
            .presets
            .iter()
            .map(|p| PresetView {
                id: &p.id,
                name: &p.name,
                aliases: &p.aliases,
                groups: &p.groups,
                source: &p.source,
                speakers: p.speakers.iter().map(SpeakerView::from).collect(),
            })
            .collect(),
    })
}

/// One line of `GET /layouts`.
#[derive(Serialize)]
pub struct LayoutSummary {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    based_on: Option<String>,
    speaker_count: usize,
    active: bool,
}

#[derive(Serialize)]
pub struct LayoutList {
    /// The saved layout in use; `null` when the layout in use is not saved.
    active: Option<String>,
    layouts: Vec<LayoutSummary>,
}

/// A saved layout: `GET /layout`'s fields with its id.
#[derive(Serialize)]
pub struct SavedLayoutView {
    id: String,
    active: bool,
    #[serde(flatten)]
    layout: LayoutView,
    /// After a change that put the layout in use: how it is wired.
    #[serde(skip_serializing_if = "Option::is_none")]
    routing_mode: Option<&'static str>,
    /// Then also: the speakers that play nothing until they are wired.
    #[serde(skip_serializing_if = "Option::is_none")]
    needs_wiring: Option<Vec<String>>,
}

fn view(library: &LayoutLibrary, id: &str, wiring: Option<Wiring>) -> Option<SavedLayoutView> {
    let s = library.get(id)?;
    let (routing_mode, needs_wiring) = match wiring {
        Some(w) => (Some(w.mode), Some(w.needs_wiring)),
        None => (None, None),
    };
    Some(SavedLayoutView {
        id: s.id.clone(),
        active: library.active() == Some(id),
        layout: LayoutView::from(&s.layout),
        routing_mode,
        needs_wiring,
    })
}

/// GET /api/v1/layouts
pub async fn list_layouts(State(state): State<AppState>) -> Json<LayoutList> {
    let library = state.layouts.library();
    Json(LayoutList {
        layouts: library
            .saved
            .iter()
            .map(|s| LayoutSummary {
                id: s.id.clone(),
                name: s.layout.name.clone(),
                based_on: s.layout.based_on.clone(),
                speaker_count: s.layout.speakers.len(),
                active: library.active() == Some(&s.id),
            })
            .collect(),
        active: library.active.clone(),
    })
}

/// GET /api/v1/layouts/{id}
pub async fn get_saved(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SavedLayoutView>, ApiError> {
    view(&state.layouts.library(), &id, None)
        .map(Json)
        .ok_or_else(|| not_found(&id))
}

/// POST /api/v1/layouts - Save a layout
///
/// Takes what `POST /layout` takes, but does not play on it: with a
/// `preset`, a copy to edit. With neither preset nor speakers it saves the
/// layout in use, which then is the active one.
pub async fn create(
    State(state): State<AppState>,
    Json(request): Json<LayoutRequest>,
) -> Result<(StatusCode, Json<SavedLayoutView>), ApiError> {
    let _gate = state.layouts.gate.lock().await;
    let mut library = state.layouts.library();
    let current = request.names_no_layout();
    let layout = if current {
        let mut layout = state.engine.read().await.layout.clone().ok_or_else(|| {
            error_response(
                StatusCode::CONFLICT,
                "no layout is in use; give a preset or speakers",
            )
        })?;
        if let Some(name) = request.name {
            check_layout_name(&name)?;
            layout.name = name;
        }
        layout
    } else {
        layout_from_request(request)?
    };
    let id = library
        .add(layout.clone())
        .map_err(|e| error_response(StatusCode::CONFLICT, e))?;
    let wiring = if current {
        let now = chosen_routes(&state).await;
        let old = library.active.clone();
        library.leave_active(now.clone());
        library.active = Some(id.clone());
        let wiring = put_in_use(&state, layout, now, &[], library.clone()).await?;
        let (old, new) = (old.as_deref(), id.as_str());
        follow_layout(&state, LayoutChange::Saved { old, new }).await;
        Some(wiring)
    } else {
        keep(&state, library.clone()).await;
        None
    };
    let view = view(&library, &id, wiring).ok_or_else(|| not_found(&id))?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// PUT /api/v1/layouts/{id} - Change a saved layout
///
/// With `speakers` (or a `preset`) it replaces them; with only a `name` it
/// renames the layout. The id stays. A change to the active layout applies
/// at once.
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut request): Json<LayoutRequest>,
) -> Result<Json<SavedLayoutView>, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    let mut library = state.layouts.library();
    let old = library.get(&id).ok_or_else(|| not_found(&id))?;
    let old_layout = old.layout.clone();
    let name = request
        .name
        .take()
        .unwrap_or_else(|| old_layout.name.clone());
    check_layout_name(&name)?;
    let mut layout = if request.names_no_layout() {
        old_layout
    } else {
        let keeps_origin = request.names_no_preset();
        let mut new = layout_from_request(request)?;
        if keeps_origin {
            new.based_on = old_layout.based_on;
        }
        new
    };
    layout.name = name;
    let saved = library.get_mut(&id).ok_or_else(|| not_found(&id))?;
    saved.layout = layout.clone();
    let wiring = if library.active() == Some(&id) {
        let now = chosen_routes(&state).await;
        Some(put_in_use(&state, layout, now, &[], library.clone()).await?)
    } else {
        keep(&state, library.clone()).await;
        None
    };
    view(&library, &id, wiring)
        .map(Json)
        .ok_or_else(|| not_found(&id))
}

/// DELETE /api/v1/layouts/{id}
///
/// Deleting the active layout changes nothing that plays: it stays the
/// layout in use, no longer saved.
pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    let mut library = state.layouts.library();
    if library.get(&id).is_none() {
        return Err(not_found(&id));
    }
    library.saved.retain(|s| s.id != id);
    let in_use = library.active() == Some(&id);
    if in_use {
        library.active = None;
    }
    keep(&state, library).await;
    follow_layout(&state, LayoutChange::Removed { id: &id, in_use }).await;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/v1/layouts/{id}/activate - Play on a saved layout
///
/// While audio plays this is a short mute, not a click.
pub async fn activate(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SavedLayoutView>, ApiError> {
    let _gate = state.layouts.gate.lock().await;
    let mut library = state.layouts.library();
    let target = library.get(&id).ok_or_else(|| not_found(&id))?.clone();
    target
        .layout
        .validate()
        .map_err(|e| error_response(StatusCode::CONFLICT, e.to_string()))?;
    let now = chosen_routes(&state).await;
    let remembered = if library.active() == Some(&id) {
        Vec::new() // in use already: its wiring is the current one
    } else {
        target.routes
    };
    let old = library.active.clone();
    library.leave_active(now.clone());
    library.active = Some(id.clone());
    let wiring = put_in_use(&state, target.layout, now, &remembered, library.clone()).await?;
    if old.as_ref() != Some(&id) {
        let old = old.as_deref();
        follow_layout(&state, LayoutChange::Switched { old }).await;
    }
    view(&library, &id, Some(wiring))
        .map(Json)
        .ok_or_else(|| not_found(&id))
}

// ===== Files =====

/// An exported layout. Readers ignore fields they do not know; a change
/// that they must not ignore raises `version`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutFile {
    /// Always [`FILE_FORMAT`].
    pub format: String,
    pub version: u32,
    pub layout: SpeakerLayout,
}

impl LayoutFile {
    pub fn new(layout: SpeakerLayout) -> Self {
        Self {
            format: FILE_FORMAT.into(),
            version: FILE_VERSION,
            layout,
        }
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        // Not through a `Value`, which widens f32 angles to 17 digits.
        serde_json::to_string_pretty(self).map(|s| s + "\n")
    }

    /// Read a file, saying in plain words what is wrong with it.
    pub fn from_value(value: serde_json::Value) -> Result<Self, String> {
        if value["format"] != FILE_FORMAT {
            return Err(format!(
                "this is not an Audio Ninja layout file (its \"format\" is not {FILE_FORMAT:?})"
            ));
        }
        match value["version"].as_u64() {
            Some(v) if v > FILE_VERSION as u64 => {
                return Err(format!(
                    "this layout file has version {v}, made by a newer Audio Ninja; \
                     this one reads up to version {FILE_VERSION}"
                ));
            }
            Some(v) if v > 0 => {}
            _ => return Err("this layout file has no valid \"version\"".into()),
        }
        let file: Self = serde_json::from_value(value)
            .map_err(|e| format!("this layout file is broken: {e}"))?;
        file.layout.validate().map_err(|e| e.to_string())?;
        Ok(file)
    }
}

type Download = ([(HeaderName, String); 2], String);

/// GET /api/v1/layouts/{id}/export - The layout as a file
pub async fn export(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Download, ApiError> {
    let library = state.layouts.library();
    let saved = library.get(&id).ok_or_else(|| not_found(&id))?;
    let json = LayoutFile::new(saved.layout.clone())
        .to_json()
        .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    // Ids are slugs, safe in a header and a file name.
    let name = format!("attachment; filename=\"{id}.layout.json\"");
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".into()),
            (header::CONTENT_DISPOSITION, name),
        ],
        json,
    ))
}

/// POST /api/v1/layouts/import - Save the layout in an exported file
///
/// Always a new layout, with the name in the file; it does not play on it.
pub async fn import(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Result<(StatusCode, Json<SavedLayoutView>), ApiError> {
    let file =
        LayoutFile::from_value(body).map_err(|e| error_response(StatusCode::BAD_REQUEST, e))?;
    check_layout_name(&file.layout.name)?;
    let _gate = state.layouts.gate.lock().await;
    let mut library = state.layouts.library();
    let id = library
        .add(file.layout)
        .map_err(|e| error_response(StatusCode::CONFLICT, e))?;
    keep(&state, library.clone()).await;
    let view = view(&library, &id, None).ok_or_else(|| not_found(&id))?;
    Ok((StatusCode::CREATED, Json(view)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(speaker: &str, sink: &str, channel: usize) -> Route {
        Route {
            speaker_id: speaker.into(),
            sink_id: sink.into(),
            channel,
            trim_db: 0.0,
            delay_ms: 0.0,
            peq: Vec::new(),
        }
    }

    fn named(name: &str) -> SpeakerLayout {
        SpeakerLayout {
            name: name.into(),
            ..SpeakerLayout::stereo()
        }
    }

    #[test]
    fn test_slugs() {
        for (name, want) in [
            ("Living room (5.1)", "living-room-5-1"),
            ("  Sofa  ", "sofa"),
            ("日本", "layout"),
            ("9.1.6", "9-1-6"),
        ] {
            assert_eq!(slug(name), want);
        }
        let long = slug(&"ab ".repeat(40));
        assert!(long.len() <= MAX_SLUG && is_valid_id(&long), "{long}");
    }

    #[test]
    fn test_ids_are_unique_and_leave_paths_free() {
        let mut lib = LayoutLibrary::default();
        assert_eq!(lib.add(named("Sofa")).unwrap(), "sofa");
        assert_eq!(lib.add(named("sofa!")).unwrap(), "sofa-2");
        assert_eq!(lib.add(named("Presets")).unwrap(), "presets-2");
        assert_eq!(lib.add(named("Import")).unwrap(), "import-2");
        while lib.saved.len() < MAX_SAVED {
            lib.add(named("x")).unwrap();
        }
        assert!(lib.add(named("one too many")).is_err());
    }

    #[test]
    fn test_library_repairs_an_edited_file() {
        let saved = |id: &str, name: &str| SavedLayout {
            id: id.into(),
            layout: named(name),
            routes: Vec::new(),
        };
        let mut cfg = DaemonConfig {
            saved_layouts: vec![saved("a", "A"), saved("a", "Again"), saved("no way", "B")],
            active_layout: Some("a".into()),
            layout: Some(named("A")),
            ..Default::default()
        };
        let lib = LayoutLibrary::from_config(&cfg);
        let ids: Vec<&str> = lib.saved.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["a", "again", "b"]);
        assert_eq!(lib.active(), Some("a"));
        // The layout in use was changed in the file: nothing is active.
        cfg.layout = Some(named("Other"));
        assert_eq!(LayoutLibrary::from_config(&cfg).active(), None);
    }

    #[test]
    fn test_merge_keeps_what_is_wired_and_recalls_the_rest() {
        let ids: Vec<String> = ["FL", "FR", "C", "SL"].map(String::from).to_vec();
        let now = [route("FL", "a", 0), route("FR", "a", 3), route("X", "a", 1)];
        let mut fl_before = route("FL", "b", 0);
        fl_before.trim_db = -3.0;
        let remembered = [fl_before, route("C", "a", 3), route("SL", "a", 1)];
        let merged = merge_routes(&ids, &now, &remembered);
        // FL keeps its wiring of now; C's old channel is FR's; X is gone, so
        // its channel is free for SL.
        assert_eq!(
            merged,
            [
                route("FL", "a", 0),
                route("FR", "a", 3),
                route("SL", "a", 1)
            ]
        );
        assert!(merge_routes(&ids, &[], &[]).is_empty());
    }

    #[test]
    fn test_files_round_trip_and_refuse_what_they_cannot_read() {
        let mut layout = SpeakerLayout::immersive_9_1_6();
        layout.speakers[0].azimuth = -29.7;
        layout.speakers[1].latency = std::time::Duration::from_micros(1234);
        layout.speakers[2].label = None;
        let file = LayoutFile::new(layout);
        let text = file.to_json().unwrap();
        assert!(text.contains("-29.7,"), "{text}");
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let read = LayoutFile::from_value(value.clone()).unwrap();
        assert_eq!(read, file);
        assert_eq!(read.to_json().unwrap(), text);

        let with = |key: &str, v: serde_json::Value| {
            let mut value = value.clone();
            value[key] = v;
            LayoutFile::from_value(value)
        };
        assert!(with("note", "unknown fields are fine".into()).is_ok());
        assert!(with("version", 2.into()).unwrap_err().contains("newer"));
        assert!(with("version", 0.into()).is_err());
        assert!(with("format", "other".into()).is_err());
        assert!(with("layout", serde_json::json!({"name": "x"})).is_err());
        assert!(with("layout", serde_json::json!({"name": "x", "speakers": []})).is_err());
        assert!(LayoutFile::from_value(serde_json::Value::Null).is_err());
    }
}
