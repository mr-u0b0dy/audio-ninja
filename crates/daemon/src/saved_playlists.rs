// SPDX-License-Identifier: Apache-2.0

//! Playlists: titles saved under a name, to play again.
//!
//! - `GET /api/v1/playlists`: their names.
//! - `POST /api/v1/playlists`: save the queue as one, or make an empty one.
//! - `GET|PUT|DELETE /api/v1/playlists/{id}`: see, rename or delete one.
//! - `POST /api/v1/playlists/{id}/play`: play it in place of the queue.
//! - `POST /api/v1/playlists/{id}/queue`: add it to the queue.
//! - `POST /api/v1/playlists/{id}/items`, `…/move`,
//!   `DELETE /api/v1/playlists/{id}/items/{item}`: change what is in it.
//!
//! A playlist holds the same items as the queue, and each is checked again
//! when it plays, so one whose file is gone is skipped. Each playlist is a
//! file of its own in the folder `playlists` beside the setup file: they can
//! be long, and the setup is written and sent to clients at every change.
//!
//! The playlist files that radio stations link to are in `playlist.rs`.

use std::path::{Path as FsPath, PathBuf};
use std::sync::{Mutex, MutexGuard};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{delete, get, post};
use axum::Router;
use serde::{Deserialize, Serialize};

use audio_ninja::layout::is_valid_id;

use crate::api::{error_response, ApiError};
use crate::queue::{self, QueueItem, QueueView};
use crate::AppState;

/// The folder beside the setup file.
const FOLDER: &str = "playlists";
const ENDING: &str = "toml";
/// Most playlists kept.
pub const MAX_PLAYLISTS: usize = 200;
/// Longest name, in characters.
const MAX_NAME: usize = 64;
/// Files that Windows doesn't allow, whatever their ending.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// One playlist, as its file has it. The file's name is its id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    #[serde(skip)]
    pub id: String,
    pub name: String,
    /// Goes up with every change while the daemon runs.
    #[serde(skip)]
    pub revision: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<QueueItem>,
}

/// A playlist without what is in it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    pub item_count: usize,
    /// Another number than before means that something in it has changed.
    pub revision: u64,
}

impl From<&Playlist> for PlaylistSummary {
    fn from(p: &Playlist) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            item_count: p.items.len(),
            revision: p.revision,
        }
    }
}

/// What `GET /playlists` and the `playlists` event show.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaylistsView {
    pub playlists: Vec<PlaylistSummary>,
}

/// A whole playlist.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaylistView {
    #[serde(flatten)]
    pub summary: PlaylistSummary,
    pub items: Vec<QueueItem>,
}

impl From<&Playlist> for PlaylistView {
    fn from(p: &Playlist) -> Self {
        Self {
            summary: p.into(),
            items: p.items.clone(),
        }
    }
}

/// The playlists, in the order of their names.
#[derive(Default)]
pub struct PlaylistService {
    /// Where their files are; `None` when nothing is kept.
    folder: Option<PathBuf>,
    lists: Mutex<Vec<Playlist>>,
    /// Held while a file is written, so that changes land one by one.
    gate: tokio::sync::Mutex<()>,
}

impl PlaylistService {
    /// Keep them beside the setup file at `setup`.
    pub fn saved_with(setup: &FsPath) -> Self {
        Self {
            folder: Some(setup.with_file_name(FOLDER)),
            ..Self::default()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Playlist>> {
        self.lists.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn file(&self, id: &str) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(format!("{id}.{ENDING}")))
    }

    /// Read the saved ones. A file that can't be read stays as it is, and is
    /// named in the warnings. Blocks.
    pub fn restore(&self) -> Vec<String> {
        let Some(folder) = &self.folder else {
            return Vec::new();
        };
        let files = match std::fs::read_dir(folder) {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(e) => return vec![format!("the playlists could not be read: {e}")],
        };
        let mut warnings = Vec::new();
        let mut lists = Vec::new();
        for path in files.flatten().map(|f| f.path()) {
            if path.extension().is_none_or(|e| e != ENDING) {
                continue;
            }
            match read(&path) {
                Ok(list) => lists.push(list),
                Err(e) => warnings.push(format!("playlist {} ignored: {e}", path.display())),
            }
        }
        sort(&mut lists);
        if lists.len() > MAX_PLAYLISTS {
            warnings.push(format!("only the first {MAX_PLAYLISTS} playlists are used"));
            lists.truncate(MAX_PLAYLISTS);
        }
        *self.lock() = lists;
        warnings
    }

    pub fn view(&self) -> PlaylistsView {
        PlaylistsView {
            playlists: self.lock().iter().map(PlaylistSummary::from).collect(),
        }
    }

    pub fn get(&self, id: &str) -> Option<Playlist> {
        self.lock().iter().find(|p| p.id == id).cloned()
    }

    /// The name of a playlist that has the library track `path` in it.
    pub fn with(&self, path: &str) -> Option<String> {
        let has = |p: &&Playlist| p.items.iter().any(|i| i.library.as_deref() == Some(path));
        self.lock().iter().find(has).map(|p| p.name.clone())
    }

    fn named(&self, name: &str) -> Option<Playlist> {
        let same = |p: &&Playlist| p.name.to_lowercase() == name.to_lowercase();
        self.lock().iter().find(same).cloned()
    }

    /// A free id made from `name`, which is also free as a file.
    fn new_id(&self, name: &str) -> String {
        let base = if name.chars().any(|c| c.is_ascii_alphanumeric()) {
            crate::layouts::slug(name)
        } else {
            "playlist".into()
        };
        let free = |id: &String| {
            !DEVICES.contains(&id.as_str())
                && self.get(id).is_none()
                && !self.file(id).is_some_and(|f| f.exists())
        };
        std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(free)
            .expect("an endless supply of numbers")
    }

    /// Write `list` to its file, then use it in place of the one with its id.
    /// Blocks.
    fn keep(&self, mut list: Playlist) -> std::io::Result<Playlist> {
        if let Some(path) = self.file(&list.id) {
            write(&path, &list)?;
        }
        list.revision += 1;
        let mut lists = self.lock();
        lists.retain(|p| p.id != list.id);
        lists.push(list.clone());
        sort(&mut lists);
        Ok(list)
    }

    /// Blocks.
    fn forget(&self, id: &str) -> std::io::Result<()> {
        if let Some(path) = self.file(id) {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        self.lock().retain(|p| p.id != id);
        Ok(())
    }
}

fn sort(lists: &mut [Playlist]) {
    lists.sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
}

fn read(path: &FsPath) -> Result<Playlist, String> {
    let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if !is_valid_id(id) {
        return Err("its file's name may only have the letters a to z, numbers and -".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut list: Playlist = toml::from_str(&text).map_err(|e| e.message().to_string())?;
    list.id = id.into();
    if list.name.trim().is_empty() {
        list.name = id.into();
    }
    list.items.truncate(queue::MAX_ITEMS);
    Ok(list)
}

/// By way of another file, so that a crash never leaves half of one.
fn write(path: &FsPath, list: &Playlist) -> std::io::Result<()> {
    use std::io::Write;

    let text = toml::to_string_pretty(list).map_err(std::io::Error::other)?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let half = path.with_extension("tmp");
    let mut file = std::fs::File::create(&half)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&half, path)
}

// ===== API =====

fn bad(msg: impl Into<String>) -> ApiError {
    error_response(StatusCode::BAD_REQUEST, msg)
}

fn conflict(msg: impl Into<String>) -> ApiError {
    error_response(StatusCode::CONFLICT, msg)
}

fn find(state: &AppState, id: &str) -> Result<Playlist, ApiError> {
    state.playlists.get(id).ok_or_else(|| {
        error_response(
            StatusCode::NOT_FOUND,
            format!("there is no playlist {id:?}"),
        )
    })
}

fn check_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(bad(format!("the name must be 1 to {MAX_NAME} characters")));
    }
    Ok(name.into())
}

fn name_taken(name: &str) -> ApiError {
    conflict(format!("there is a playlist called {name:?} already"))
}

/// Run work on the playlists' files off the async runtime. The caller holds
/// the gate.
async fn on_disk<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&PlaylistService) -> std::io::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let service = state.playlists.clone();
    let done = tokio::task::spawn_blocking(move || f(&service))
        .await
        .map_err(std::io::Error::other)
        .and_then(|r| r);
    state.events.nudge();
    done.map_err(|e| {
        error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("the playlist could not be saved: {e}"),
        )
    })
}

/// Change the playlist called `id` and save it.
async fn change(
    state: &AppState,
    id: &str,
    f: impl FnOnce(&mut Playlist) -> Result<(), ApiError>,
) -> Result<Playlist, ApiError> {
    let _gate = state.playlists.gate.lock().await;
    let mut list = find(state, id)?;
    f(&mut list)?;
    on_disk(state, move |s| s.keep(list)).await
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/playlists", get(get_all).post(save))
        .route(
            "/api/v1/playlists/{id}",
            get(get_one).put(rename).delete(remove),
        )
        .route("/api/v1/playlists/{id}/play", post(play))
        .route("/api/v1/playlists/{id}/queue", post(add_to_queue))
        .route("/api/v1/playlists/{id}/items", post(add))
        .route("/api/v1/playlists/{id}/items/{item}", delete(remove_item))
        .route("/api/v1/playlists/{id}/move", post(move_item))
}

async fn get_all(State(state): State<AppState>) -> Json<PlaylistsView> {
    Json(state.playlists.view())
}

async fn get_one(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PlaylistView>, ApiError> {
    find(&state, &id).map(|p| Json((&p).into()))
}

#[derive(Deserialize)]
struct SaveRequest {
    name: String,
    /// Make one with nothing in it, not one of the queue.
    #[serde(default)]
    empty: bool,
    /// Take the place of what a playlist with this name has in it.
    #[serde(default)]
    replace: bool,
}

async fn save(
    State(state): State<AppState>,
    Json(req): Json<SaveRequest>,
) -> Result<(StatusCode, Json<PlaylistSummary>), ApiError> {
    let name = check_name(&req.name)?;
    let queued = match req.empty {
        true => Vec::new(),
        false => state.queue.unshuffled(),
    };
    if queued.is_empty() && !req.empty {
        return Err(conflict("the queue is empty"));
    }
    let _gate = state.playlists.gate.lock().await;
    let same = state.playlists.named(&name);
    let code = match same {
        Some(_) => StatusCode::OK,
        None => StatusCode::CREATED,
    };
    let mut list = match same {
        Some(same) if !req.replace => return Err(name_taken(&same.name)),
        Some(same) => same,
        None if state.playlists.lock().len() >= MAX_PLAYLISTS => {
            return Err(conflict(format!(
                "there are {MAX_PLAYLISTS} playlists already; delete one first"
            )))
        }
        None => Playlist::default(),
    };
    list.name = name;
    list.items = queued.iter().map(QueueItem::copy).collect();
    let kept = on_disk(&state, move |s| {
        if list.id.is_empty() {
            list.id = s.new_id(&list.name);
        }
        s.keep(list)
    })
    .await?;
    Ok((code, Json((&kept).into())))
}

#[derive(Deserialize)]
struct RenameRequest {
    name: String,
}

async fn rename(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<RenameRequest>,
) -> Result<Json<PlaylistSummary>, ApiError> {
    let name = check_name(&req.name)?;
    let kept = change(&state, &id, |list| {
        if let Some(other) = state.playlists.named(&name).filter(|p| p.id != list.id) {
            return Err(name_taken(&other.name));
        }
        list.name = name;
        Ok(())
    })
    .await?;
    Ok(Json((&kept).into()))
}

async fn remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let _gate = state.playlists.gate.lock().await;
    find(&state, &id)?;
    on_disk(&state, move |s| s.forget(&id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
struct PlayRequest {
    /// The item to begin with; the first if left out, or any if the queue is
    /// shuffled.
    item: Option<String>,
}

#[derive(Serialize)]
struct PlayingView {
    playing: QueueItem,
    queue: QueueView,
}

async fn play(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<PlayRequest>>,
) -> Result<Json<PlayingView>, ApiError> {
    let list = find(&state, &id)?;
    if list.items.is_empty() {
        return Err(conflict(format!("{:?} is empty", list.name)));
    }
    let items: Vec<QueueItem> = list.items.iter().map(QueueItem::copy).collect();
    let first = match body.and_then(|Json(r)| r.item) {
        Some(item) => {
            let at = list.items.iter().position(|i| i.id == item);
            let at = at.ok_or_else(|| no_item(&item))?;
            Some(items[at].id.clone())
        }
        None => None,
    };
    let playing = queue::play_instead(&state, items, first.as_deref())
        .await
        .map_err(|e| error_response(StatusCode::BAD_GATEWAY, e))?;
    let queue = state.queue.view();
    Ok(Json(PlayingView { playing, queue }))
}

#[derive(Deserialize, Default)]
struct QueueRequest {
    /// Where to insert it (0 = first); the end if left out.
    position: Option<usize>,
}

#[derive(Serialize)]
struct QueuedView {
    /// The items added, in the order they play.
    items: Vec<QueueItem>,
    queue: QueueView,
}

async fn add_to_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<QueueRequest>>,
) -> Result<(StatusCode, Json<QueuedView>), ApiError> {
    let list = find(&state, &id)?;
    let position = body.and_then(|Json(r)| r.position);
    let items = list.items.iter().map(QueueItem::copy).collect();
    let items = queue::add_all(&state, items, position)
        .await
        .map_err(conflict)?;
    let queue = state.queue.view();
    Ok((StatusCode::CREATED, Json(QueuedView { items, queue })))
}

#[derive(Deserialize)]
struct AddRequest {
    /// Exactly one of these three. A library path may be a folder's.
    library: Option<String>,
    file: Option<String>,
    url: Option<String>,
    title: Option<String>,
    /// Where to insert it (0 = first); the end if left out.
    position: Option<usize>,
}

#[derive(Serialize)]
struct AddedView {
    /// The items added, in order.
    items: Vec<QueueItem>,
    playlist: PlaylistSummary,
}

async fn add(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AddRequest>,
) -> Result<(StatusCode, Json<AddedView>), ApiError> {
    find(&state, &id)?;
    let one_of = || bad("give one of library, file and url");
    let items = match (req.library, &req.file, &req.url) {
        (Some(path), None, None) => crate::library::items_at(&state, path).await?,
        (Some(_), ..) | (None, None, None) => return Err(one_of()),
        _ => vec![QueueItem::new(req.file, req.url, req.title).map_err(bad)?],
    };
    let new = items.clone();
    let kept = change(&state, &id, move |list| {
        if list.items.len() + new.len() > queue::MAX_ITEMS {
            let most = queue::MAX_ITEMS;
            return Err(conflict(format!("a playlist holds at most {most} items")));
        }
        let at = req.position.unwrap_or(list.items.len());
        let at = at.min(list.items.len());
        list.items.splice(at..at, new);
        Ok(())
    })
    .await?;
    let playlist = (&kept).into();
    Ok((StatusCode::CREATED, Json(AddedView { items, playlist })))
}

fn no_item(id: &str) -> ApiError {
    error_response(
        StatusCode::NOT_FOUND,
        format!("the playlist has no item {id}"),
    )
}

async fn remove_item(
    State(state): State<AppState>,
    Path((id, item)): Path<(String, String)>,
) -> Result<Json<PlaylistView>, ApiError> {
    let kept = change(&state, &id, |list| {
        let before = list.items.len();
        list.items.retain(|i| i.id != item);
        match list.items.len() < before {
            true => Ok(()),
            false => Err(no_item(&item)),
        }
    })
    .await?;
    Ok(Json((&kept).into()))
}

async fn move_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<queue::MoveRequest>,
) -> Result<Json<PlaylistView>, ApiError> {
    let kept = change(&state, &id, |list| {
        let from = list.items.iter().position(|i| i.id == req.id);
        let item = list.items.remove(from.ok_or_else(|| no_item(&req.id))?);
        let to = req.to.min(list.items.len());
        list.items.insert(to, item);
        Ok(())
    })
    .await?;
    Ok(Json((&kept).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(id: &str, name: &str) -> Playlist {
        Playlist {
            id: id.into(),
            name: name.into(),
            ..Playlist::default()
        }
    }

    #[test]
    fn ids_are_free_as_names_and_as_files() {
        let dir = tempfile::tempdir().unwrap();
        let service = PlaylistService::saved_with(&dir.path().join("daemon.toml"));
        assert_eq!(service.new_id("Road trip (long)"), "road-trip-long");
        assert_eq!(service.new_id("संगीत"), "playlist");
        assert_eq!(service.new_id("Con"), "con-2");
        service.keep(list("road-trip", "Road trip")).unwrap();
        assert_eq!(service.new_id("Road trip"), "road-trip-2");
        // A file that could not be read is not written over.
        std::fs::write(dir.path().join("playlists/road-trip-2.toml"), "name = 3").unwrap();
        assert_eq!(service.new_id("Road trip"), "road-trip-3");
    }

    #[test]
    fn files_come_back_by_name_and_a_damaged_one_stays() {
        let dir = tempfile::tempdir().unwrap();
        let setup = dir.path().join("daemon.toml");
        let service = PlaylistService::saved_with(&setup);
        assert!(service.restore().is_empty());
        service.keep(list("b", "zebra")).unwrap();
        service.keep(list("a", "Yak")).unwrap();
        let damaged = dir.path().join("playlists/damaged.toml");
        std::fs::write(&damaged, "name = [").unwrap();
        std::fs::write(dir.path().join("playlists/by-hand.toml"), "").unwrap();

        let service = PlaylistService::saved_with(&setup);
        let warnings = service.restore();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("damaged.toml"));
        let names: Vec<String> = service
            .view()
            .playlists
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["by-hand", "Yak", "zebra"]);
        assert!(damaged.exists());

        service.forget("a").unwrap();
        assert!(!dir.path().join("playlists/a.toml").exists());
    }
}
