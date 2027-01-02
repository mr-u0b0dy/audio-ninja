// SPDX-License-Identifier: Apache-2.0

//! The music library: folders of the daemon's computer to browse, and files
//! sent from a phone or browser.
//!
//! - `GET /api/v1/library?path=`: the folders and tracks at a library path,
//!   with tags; the library's folders without one.
//! - `POST /api/v1/library/queue`: queue a track or a whole folder.
//! - `POST /api/v1/library/upload?name=`: store the request's body.
//!   `DELETE /api/v1/library/uploads/{name}`: delete an upload.
//! - `GET|POST /api/v1/library/folders`, `DELETE …/folders/{id}`,
//!   `POST /api/v1/library/uploads`: the settings.
//! - `POST /api/v1/library/rescan`: read the tags again.
//!
//! Clients name files by library path (`paths.rs`), which cannot lead out of
//! the folders the user chose. Those folders are only ever read; the daemon
//! writes and deletes in its own uploads folder alone (`uploads.rs`). The
//! settings are kept in the setup file (`[library]`).

mod index;
pub mod paths;
pub mod uploads;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use audio_ninja::tags::AudioFile;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Json;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Semaphore};

use crate::api::{error_response, ApiError};
use crate::audio_engine::PlayState;
use crate::queue::{QueueItem, QueueView};
use crate::AppState;
use index::{Index, Item, Known};
use paths::{NameError, PathError};
pub use uploads::UploadSettings;
use uploads::{Chunk, UploadError};

/// The id of the uploads folder in library paths.
pub const UPLOADS: &str = "uploads";
/// Most folders in the library.
const MAX_FOLDERS: usize = 100;
/// Longest folder name, in characters.
const MAX_NAME: usize = 64;
/// Entries of one kind that one listing returns.
const MAX_LISTED: usize = 10_000;
/// Most tracks queued at once.
const MAX_QUEUED: usize = 1_000;
/// How long a listing reads tags that the scan has not reached.
const READ_BUDGET: Duration = Duration::from_millis(400);
/// Uploads that can arrive at the same time.
const MAX_UPLOADS: usize = 4;
/// An upload that sends nothing for this long is dropped.
const STALL: Duration = Duration::from_secs(30);
/// How often old uploads are deleted.
const CLEAN_UP_INTERVAL: Duration = Duration::from_secs(3600);

/// A folder of the daemon's computer in the library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryFolder {
    /// The first part of its library paths. Made from the name.
    pub id: String,
    pub name: String,
    pub path: String,
}

/// `[library]` in the setup file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryConfig {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<LibraryFolder>,
    #[serde(skip_serializing_if = "is_default_uploads")]
    pub uploads: UploadSettings,
}

fn is_default_uploads(u: &UploadSettings) -> bool {
    *u == UploadSettings::default()
}

impl LibraryConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The library, shared by the API and the queue.
pub struct Library {
    config: Mutex<LibraryConfig>,
    /// Where uploads go unless the setup says otherwise.
    uploads_dir: Option<PathBuf>,
    index: Arc<Index>,
    /// Held while an upload gets its name and old ones are deleted.
    uploads_gate: Mutex<()>,
    slots: Arc<Semaphore>,
}

/// The uploads folder that goes with a setup file: in the user's data
/// folder, or beside a setup file kept somewhere else.
pub fn uploads_dir_for(setup_file: &Path) -> Option<PathBuf> {
    if crate::persist::ConfigStore::default_path().as_deref() == Some(setup_file) {
        return dirs::data_local_dir().map(|d| d.join("audio-ninja").join(UPLOADS));
    }
    let file = std::path::absolute(setup_file).ok()?;
    Some(file.with_file_name(UPLOADS))
}

/// Check that `path` can be a library folder, and return its real path.
fn check_folder(path: &str) -> Result<PathBuf, String> {
    let given = Path::new(path);
    if !given.is_absolute() {
        return Err(format!("{path:?} is not a full path"));
    }
    let real = given
        .canonicalize()
        .map_err(|e| format!("{path:?} cannot be opened: {e}"))?;
    if !real.is_dir() {
        return Err(format!("{path:?} is not a folder"));
    }
    if real.parent().is_none() {
        return Err("a whole drive cannot be a library folder; pick a folder on it".into());
    }
    std::fs::read_dir(&real).map_err(|e| format!("{path:?} cannot be read: {e}"))?;
    Ok(real)
}

/// An id for a folder called `name` that none of `taken` uses.
fn folder_id(name: &str, taken: &[LibraryFolder]) -> String {
    let base = if name.chars().any(|c| c.is_ascii_alphanumeric()) {
        crate::layouts::slug(name)
    } else {
        "folder".into()
    };
    std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|id| id != UPLOADS && taken.iter().all(|f| f.id != *id))
        .expect("an endless supply of numbers")
}

fn default_name(path: &str) -> String {
    let name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().chars().take(MAX_NAME).collect())
        .unwrap_or_default();
    if String::is_empty(&name) {
        "Music".into()
    } else {
        name
    }
}

/// `~/Music` is the home folder of the daemon's user.
fn expand_home(path: &str) -> String {
    match (path.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest).to_string_lossy().into_owned(),
        _ => path.into(),
    }
}

impl Library {
    pub fn new(uploads_dir: Option<PathBuf>) -> Self {
        Self {
            config: Mutex::default(),
            uploads_dir,
            index: Arc::default(),
            uploads_gate: Mutex::default(),
            slots: Arc::new(Semaphore::new(MAX_UPLOADS)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, LibraryConfig> {
        self.config.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn config(&self) -> LibraryConfig {
        self.lock().clone()
    }

    /// Take over the stored settings. Folders written by hand get the name
    /// and id they lack; ones that cannot be used now stay, and are named in
    /// the warnings.
    pub fn restore(&self, stored: &LibraryConfig) -> Vec<String> {
        let mut warnings = Vec::new();
        let mut cfg = stored.clone();
        if let Err(e) = cfg.uploads.check() {
            warnings.push(format!("stored upload limits ignored: {e}"));
            cfg.uploads = UploadSettings {
                enabled: cfg.uploads.enabled,
                dir: cfg.uploads.dir,
                ..Default::default()
            };
        }
        let mut folders: Vec<LibraryFolder> = Vec::new();
        for mut f in std::mem::take(&mut cfg.folders) {
            f.path = expand_home(&f.path);
            if f.name.trim().is_empty() {
                f.name = default_name(&f.path);
            }
            let usable = paths::is_plain_name(&f.id)
                && f.id != UPLOADS
                && folders.iter().all(|o| o.id != f.id);
            if !usable {
                f.id = folder_id(&f.name, &folders);
            }
            if let Err(e) = check_folder(&f.path) {
                warnings.push(format!("library folder {:?} is not available: {e}", f.name));
            }
            folders.push(f);
        }
        cfg.folders = folders;
        *self.lock() = cfg;
        if let Ok(dir) = self.uploads() {
            uploads::delete_partials(&dir);
        }
        self.scan();
        warnings
    }

    /// Where uploads go, if they can be used.
    fn uploads(&self) -> Result<PathBuf, String> {
        let settings = self.lock().uploads.clone();
        if !settings.enabled {
            return Err("uploads are turned off".into());
        }
        let dir = match (settings.dir, &self.uploads_dir) {
            (Some(dir), _) => PathBuf::from(expand_home(&dir)),
            (None, Some(dir)) => dir.clone(),
            (None, None) => {
                return Err(
                    "the daemon keeps no setup file, so it has no folder for uploads".into(),
                )
            }
        };
        if !dir.is_absolute() {
            return Err("the uploads folder in the setup file is not a full path".into());
        }
        // Every use goes through here, so nothing is listed in or deleted
        // from a folder that is not the daemon's.
        uploads::check(&dir).map_err(|e| e.to_string())?;
        Ok(dir)
    }

    /// The folder on disk that a library path starts in. Checked each time:
    /// a drive can come and go, or a link change.
    fn root(&self, id: &str) -> Option<PathBuf> {
        if id == UPLOADS {
            return self.uploads().ok()?.canonicalize().ok();
        }
        let path = self
            .lock()
            .folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.path.clone())?;
        check_folder(&path).ok()
    }

    /// The real root and real path of a library path.
    fn resolve(&self, path: &str) -> Result<(PathBuf, PathBuf), PathError> {
        let missing = || PathError::NotFound(path.into());
        let (id, names) = paths::split(path)?;
        let root = self.root(id).ok_or_else(missing)?;
        let real = paths::resolve(&root, &names).ok_or_else(missing)?;
        Ok((root, real))
    }

    /// The real path of a track, checked now. Blocks.
    pub fn track(&self, path: &str) -> Result<PathBuf, PathError> {
        let (_, real) = self.resolve(path)?;
        if real.is_file() && paths::is_audio_name(path) {
            Ok(real)
        } else {
            Err(PathError::NotFound(path.into()))
        }
    }

    fn scan(&self) {
        let mut roots: Vec<PathBuf> = self
            .lock()
            .folders
            .iter()
            .filter_map(|f| check_folder(&f.path).ok())
            .collect();
        roots.extend(self.uploads().ok().filter(|d| d.is_dir()));
        self.index.scan(roots);
    }
}

/// Which uploads must stay: those in the queue or a playlist, and the file the player has.
/// Taken before going to a blocking thread.
async fn in_use(state: &AppState) -> impl Fn(&Path) -> bool + Send + 'static {
    let audio = state.engine.read().await.audio();
    let queue = state.queue.clone();
    let playlists = state.playlists.clone();
    move |path: &Path| {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let library_path = format!("{UPLOADS}/{name}");
        let queued = queue
            .view()
            .items
            .iter()
            .any(|i| i.library.as_deref() == Some(library_path.as_str()));
        queued
            || playlists.with(&library_path).is_some()
            || same_file(audio.snapshot().file.as_deref(), path)
    }
}

fn same_file(loaded: Option<&Path>, path: &Path) -> bool {
    loaded.is_some_and(|l| l == path || path.canonicalize().is_ok_and(|p| p == l))
}

/// Delete old uploads now and every hour.
pub fn start_clean_up(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(CLEAN_UP_INTERVAL);
        loop {
            tick.tick().await;
            clean_up(&state).await;
        }
    });
}

async fn clean_up(state: &AppState) {
    let in_use = in_use(state).await;
    let library = state.library.clone();
    let done = tokio::task::spawn_blocking(move || {
        let Ok(dir) = library.uploads() else {
            return Ok(true);
        };
        let settings = library.config().uploads;
        let _gate = library
            .uploads_gate
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        uploads::clean_up(&dir, &settings, 0, &in_use)
    })
    .await;
    if let Ok(Err(e)) = done {
        tracing::warn!("could not clean up the uploads: {e}");
    }
}

// ===== API =====

/// A folder in a listing.
#[derive(Clone, Debug, Serialize)]
pub struct FolderView {
    pub name: String,
    /// Its library path.
    pub path: String,
    /// False when it cannot be opened now, like a drive that is not plugged in.
    pub available: bool,
}

/// A track in a listing.
#[derive(Clone, Debug, Serialize)]
pub struct TrackView {
    /// The file's name.
    pub name: String,
    /// Its library path.
    pub path: String,
    pub size_bytes: u64,
    /// The title tag, or the file's name without its extension.
    pub title: String,
    /// `ready`; `unread` when the tags are not read yet (ask again); or
    /// `unreadable` when the file does not open as audio.
    pub status: &'static str,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track_number: Option<u32>,
    pub duration_secs: Option<f64>,
    pub channels: Option<usize>,
    /// `stereo`, `5.1`, `7.1.4`, …
    pub layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub codec: Option<String>,
}

impl TrackView {
    fn new(dir: &str, item: &Item, known: Known) -> Self {
        let status = match &known {
            Known::Unread => "unread",
            Known::Unreadable => "unreadable",
            Known::Audio(_) => "ready",
        };
        let audio: Option<AudioFile> = match known {
            Known::Audio(a) => Some((*a).clone()),
            _ => None,
        };
        let tags = audio.as_ref().map(|a| a.tags.clone()).unwrap_or_default();
        Self {
            name: item.name.clone(),
            path: format!("{dir}/{}", item.name),
            size_bytes: item.meta.len(),
            title: tags
                .title
                .unwrap_or_else(|| paths::stem(&item.name).to_string()),
            status,
            artist: tags.artist,
            album: tags.album,
            track_number: tags.track_number,
            duration_secs: audio.as_ref().and_then(|a| a.duration_secs),
            channels: audio.as_ref().map(|a| a.channels),
            layout: audio.as_ref().and_then(|a| a.layout.clone()),
            sample_rate: audio.as_ref().map(|a| a.sample_rate),
            codec: audio.map(|a| a.codec),
        }
    }
}

/// How far the background scan is.
#[derive(Clone, Debug, Serialize)]
pub struct IndexView {
    pub scanning: bool,
    /// Tracks whose tags are read.
    pub tracks: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ListView {
    /// The library path listed; empty for the library itself.
    pub path: String,
    pub name: String,
    /// The path above; absent at the top.
    pub parent: Option<String>,
    pub folders: Vec<FolderView>,
    pub tracks: Vec<TrackView>,
    /// Some entries are left out: the folder holds too many.
    pub truncated: bool,
    pub index: IndexView,
}

/// A library folder in the settings.
#[derive(Clone, Debug, Serialize)]
pub struct FolderSetting {
    pub id: String,
    pub name: String,
    /// Where it is on the daemon's computer.
    pub path: String,
    pub available: bool,
    /// Why it is not available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UploadsView {
    pub enabled: bool,
    pub available: bool,
    /// Why files cannot be uploaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Where they go on the daemon's computer.
    pub path: Option<String>,
    pub max_file_mb: u32,
    pub max_total_mb: u32,
    pub keep_days: u32,
    pub files: usize,
    pub used_bytes: u64,
    /// The file name extensions accepted.
    pub extensions: Vec<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SettingsView {
    pub folders: Vec<FolderSetting>,
    pub uploads: UploadsView,
    pub index: IndexView,
}

impl Library {
    fn index_view(&self) -> IndexView {
        let (tracks, scanning) = self.index.status();
        IndexView { scanning, tracks }
    }

    fn settings_view(&self) -> SettingsView {
        let cfg = self.config();
        let folders = cfg
            .folders
            .into_iter()
            .map(|f| {
                let error = check_folder(&f.path).err();
                FolderSetting {
                    id: f.id,
                    name: f.name,
                    path: f.path,
                    available: error.is_none(),
                    error,
                }
            })
            .collect();
        let dir = self.uploads();
        let (files, used_bytes) = dir.as_deref().map(uploads::usage).unwrap_or_default();
        SettingsView {
            folders,
            uploads: UploadsView {
                enabled: cfg.uploads.enabled,
                available: dir.is_ok(),
                path: dir.as_ref().ok().map(|d| d.display().to_string()),
                error: dir.err(),
                max_file_mb: cfg.uploads.max_file_mb,
                max_total_mb: cfg.uploads.max_total_mb,
                keep_days: cfg.uploads.keep_days,
                files,
                used_bytes,
                extensions: paths::EXTENSIONS.to_vec(),
            },
            index: self.index_view(),
        }
    }

    /// The library's folders, as the top of the listing.
    fn top(&self) -> ListView {
        let cfg = self.config();
        let mut folders: Vec<FolderView> = cfg
            .folders
            .iter()
            .map(|f| FolderView {
                name: f.name.clone(),
                path: f.id.clone(),
                available: check_folder(&f.path).is_ok(),
            })
            .collect();
        if self.uploads().is_ok() {
            folders.push(FolderView {
                name: "Uploads".into(),
                path: UPLOADS.into(),
                available: true,
            });
        }
        ListView {
            path: String::new(),
            name: "Library".into(),
            parent: None,
            folders,
            tracks: Vec::new(),
            truncated: false,
            index: self.index_view(),
        }
    }

    fn list(&self, path: &str) -> Result<ListView, PathError> {
        let (id, names) = paths::split(path)?;
        let name = match names.last() {
            Some(n) => n.to_string(),
            None if id == UPLOADS => "Uploads".into(),
            None => self
                .lock()
                .folders
                .iter()
                .find(|f| f.id == id)
                .map_or_else(|| id.into(), |f| f.name.clone()),
        };
        // Nothing uploaded yet: an empty folder, not a missing one.
        let unused = path == UPLOADS && self.uploads().is_ok_and(|d| !d.exists());
        let (mut folders, mut files) = if unused {
            (Vec::new(), Vec::new())
        } else {
            let (root, dir) = self.resolve(path)?;
            index::list(&root, &dir).map_err(|_| PathError::NotFound(path.into()))?
        };
        let truncated = folders.len() > MAX_LISTED || files.len() > MAX_LISTED;
        folders.truncate(MAX_LISTED);
        files.truncate(MAX_LISTED);
        let until = Instant::now() + READ_BUDGET;
        let tracks = files
            .iter()
            .map(|f| {
                let known = if Instant::now() < until {
                    self.index.read(&f.real, &f.meta)
                } else {
                    self.index.get(&f.real, &f.meta)
                };
                TrackView::new(path, f, known)
            })
            .collect();
        Ok(ListView {
            path: path.into(),
            name,
            parent: Some(path.rsplit_once('/').map_or("", |(up, _)| up).into()),
            folders: folders
                .into_iter()
                .map(|f| FolderView {
                    path: format!("{path}/{}", f.name),
                    name: f.name,
                    available: true,
                })
                .collect(),
            tracks,
            truncated,
            index: self.index_view(),
        })
    }

    /// The tracks a library path stands for: itself, or everything in the
    /// folder and the folders inside it, in listing order.
    fn tracks_at(&self, path: &str) -> Result<Vec<TrackView>, ApiError> {
        let (root, real) = self.resolve(path).map_err(path_error)?;
        if real.is_file() {
            let real = self.track(path).map_err(path_error)?;
            let missing = || path_error(PathError::NotFound(path.into()));
            let (dir, name) = path.rsplit_once('/').ok_or_else(missing)?;
            let item = Item {
                name: name.into(),
                meta: std::fs::metadata(&real).map_err(|_| missing())?,
                real,
            };
            let known = self.index.read(&item.real, &item.meta);
            if known == Known::Unreadable {
                return Err(error_response(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    format!("{name:?} does not open as audio"),
                ));
            }
            return Ok(vec![TrackView::new(dir, &item, known)]);
        }
        let mut found = Vec::new();
        self.collect(&root, &real, path, 0, &mut Vec::new(), &mut found)?;
        if found.is_empty() {
            return Err(error_response(
                StatusCode::NOT_FOUND,
                format!("{path:?} holds no tracks"),
            ));
        }
        Ok(found)
    }

    fn collect(
        &self,
        root: &Path,
        dir: &Path,
        path: &str,
        depth: usize,
        above: &mut Vec<PathBuf>,
        found: &mut Vec<TrackView>,
    ) -> Result<(), ApiError> {
        // A link back up would go round for ever.
        if depth > index::MAX_DEPTH || above.iter().any(|a| a == dir) {
            return Ok(());
        }
        let Ok((folders, files)) = index::list(root, dir) else {
            return Ok(());
        };
        for f in &files {
            let known = self.index.get(&f.real, &f.meta);
            if known == Known::Unreadable {
                continue;
            }
            if found.len() >= MAX_QUEUED {
                return Err(error_response(
                    StatusCode::CONFLICT,
                    format!("more than {MAX_QUEUED} tracks; queue the folders inside one by one"),
                ));
            }
            found.push(TrackView::new(path, f, known));
        }
        above.push(dir.to_path_buf());
        for f in &folders {
            let below = format!("{path}/{}", f.name);
            self.collect(root, &f.real, &below, depth + 1, above, found)?;
        }
        above.pop();
        Ok(())
    }

    fn add_folder(&self, path: &str, name: Option<String>) -> Result<LibraryFolder, ApiError> {
        let bad = |msg: String| error_response(StatusCode::BAD_REQUEST, msg);
        let path = expand_home(path.trim());
        let real = check_folder(&path).map_err(bad)?;
        // Kept as given, so that it still reads like the user's own path.
        let has_dots = Path::new(&path)
            .components()
            .any(|c| c == std::path::Component::ParentDir);
        let path = if has_dots {
            real.to_string_lossy().into_owned()
        } else {
            path
        };
        let name = match name.map(|n| n.trim().to_string()) {
            Some(n) if !n.is_empty() => n,
            _ => default_name(&path),
        };
        if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
            return Err(bad(format!("the name must be 1 to {MAX_NAME} characters")));
        }
        let uploads = self.uploads().ok().and_then(|d| d.canonicalize().ok());
        if uploads.is_some_and(|u| real.starts_with(u)) {
            return Err(bad("the uploads folder is in the library already".into()));
        }
        let mut cfg = self.lock();
        if cfg.folders.len() >= MAX_FOLDERS {
            return Err(error_response(
                StatusCode::CONFLICT,
                format!("the library has {MAX_FOLDERS} folders already"),
            ));
        }
        for f in &cfg.folders {
            let Ok(other) = Path::new(&f.path).canonicalize() else {
                continue;
            };
            if real.starts_with(&other) || other.starts_with(&real) {
                return Err(error_response(
                    StatusCode::CONFLICT,
                    format!("it overlaps the library folder {:?}", f.name),
                ));
            }
        }
        let folder = LibraryFolder {
            id: folder_id(&name, &cfg.folders),
            name,
            path,
        };
        cfg.folders.push(folder.clone());
        Ok(folder)
    }
}

fn path_error(e: PathError) -> ApiError {
    let code = match e {
        PathError::Invalid(_) => StatusCode::BAD_REQUEST,
        PathError::NotFound(_) => StatusCode::NOT_FOUND,
    };
    error_response(code, e.to_string())
}

/// Run library work that touches the disk off the async runtime.
async fn on_disk<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&Library) -> T + Send + 'static,
) -> Result<T, ApiError> {
    let library = state.library.clone();
    tokio::task::spawn_blocking(move || f(&library))
        .await
        .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn remember(state: &AppState) {
    let cfg = state.library.config();
    state.remember(move |c| c.library = cfg).await;
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    path: String,
}

/// GET /api/v1/library?path= - The folders and tracks at a library path
pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<ListView>, ApiError> {
    on_disk(&state, move |l| {
        if q.path.is_empty() {
            Ok(l.top())
        } else {
            l.list(&q.path)
        }
    })
    .await?
    .map(Json)
    .map_err(path_error)
}

#[derive(Deserialize)]
pub struct QueueRequest {
    /// A track or folder, as `GET /library` names it.
    path: String,
    /// Where to insert it (0 = first); the end if left out.
    position: Option<usize>,
    /// Play the first of them now.
    #[serde(default)]
    play: bool,
}

#[derive(Serialize)]
pub struct QueuedView {
    /// The items added, in the order they play.
    items: Vec<QueueItem>,
    queue: QueueView,
}

/// New queue items for a track, or for every track in a folder.
pub(crate) async fn items_at(state: &AppState, path: String) -> Result<Vec<QueueItem>, ApiError> {
    let tracks = on_disk(state, move |l| l.tracks_at(&path)).await??;
    let items = tracks.into_iter().map(|t| QueueItem {
        id: crate::queue::new_id(),
        file: None,
        url: None,
        library: Some(t.path),
        title: Some(t.title),
    });
    Ok(items.collect())
}

/// POST /api/v1/library/queue - Queue a track, or every track in a folder
pub async fn queue_path(
    State(state): State<AppState>,
    Json(req): Json<QueueRequest>,
) -> Result<(StatusCode, Json<QueuedView>), ApiError> {
    let items = items_at(&state, req.path).await?;
    let items = crate::queue::add_all(&state, items, req.position)
        .await
        .map_err(|e| error_response(StatusCode::CONFLICT, e))?;
    if let (true, Some(first)) = (req.play, items.first()) {
        crate::queue::play_item(&state, &first.id)
            .await
            .map_err(|e| error_response(StatusCode::BAD_GATEWAY, e))?;
    }
    let queue = state.queue.view();
    Ok((StatusCode::CREATED, Json(QueuedView { items, queue })))
}

#[derive(Deserialize)]
pub struct UploadQuery {
    /// The file's name, with its extension.
    name: String,
}

#[derive(Serialize)]
pub struct UploadedView {
    track: TrackView,
}

impl From<UploadError> for ApiError {
    fn from(e: UploadError) -> Self {
        let code = match &e {
            UploadError::TooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
            UploadError::NotAudio => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            UploadError::Full => StatusCode::INSUFFICIENT_STORAGE,
            UploadError::Stopped => StatusCode::BAD_REQUEST,
            UploadError::Io(io) if io.kind() == std::io::ErrorKind::StorageFull => {
                StatusCode::INSUFFICIENT_STORAGE
            }
            UploadError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        error_response(code, e.to_string())
    }
}

/// What the headers already rule out.
fn check_headers(headers: &HeaderMap, settings: &UploadSettings) -> Result<(), ApiError> {
    let text = |name| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    // Nothing is unpacked here, so a small body cannot become a large file.
    if !["", "identity"].contains(&text(header::CONTENT_ENCODING).as_str()) {
        return Err(error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "send the file as it is, not compressed",
        ));
    }
    if text(header::CONTENT_TYPE).starts_with("multipart/") {
        return Err(error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "send the file itself as the body, not a form",
        ));
    }
    if text(header::CONTENT_LENGTH)
        .parse::<u64>()
        .is_ok_and(|n| n > settings.max_file())
    {
        return Err(UploadError::TooLarge(settings.max_file_mb).into());
    }
    Ok(())
}

/// POST /api/v1/library/upload?name= - Store the body as a file to play
pub async fn upload(
    State(state): State<AppState>,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, Json<UploadedView>), ApiError> {
    let library = state.library.clone();
    let dir = library
        .uploads()
        .map_err(|e| error_response(StatusCode::FORBIDDEN, e))?;
    let settings = library.config().uploads;
    let name = paths::upload_name(&q.name).map_err(|e| {
        let code = match e {
            NameError::NotAudio(_) => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            NameError::NotPlain(_) => StatusCode::BAD_REQUEST,
        };
        error_response(code, e.to_string())
    })?;
    check_headers(&headers, &settings)?;
    let slot = library.slots.clone().try_acquire_owned().map_err(|_| {
        error_response(
            StatusCode::TOO_MANY_REQUESTS,
            format!("{MAX_UPLOADS} uploads are running already; try again in a moment"),
        )
    })?;

    let in_use = in_use(&state).await;
    let (tx, rx) = mpsc::channel(8);
    let store = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let file = uploads::receive(&dir, &name, &settings, rx, &library.uploads_gate, in_use)?;
        let real = file.canonicalize().map_err(UploadError::Io)?;
        let meta = std::fs::metadata(&real).map_err(UploadError::Io)?;
        let item = Item {
            name: file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or(name),
            real,
            meta,
        };
        let known = library.index.read(&item.real, &item.meta);
        Ok::<_, UploadError>(TrackView::new(UPLOADS, &item, known))
    });

    // If this future is dropped (the sender went away) or stops early, `tx`
    // goes too, and the thread deletes what it has.
    let mut stream = body.into_data_stream();
    let mut stalled = false;
    loop {
        let chunk = match tokio::time::timeout(STALL, stream.next()).await {
            Ok(Some(Ok(data))) => Chunk::Data(data),
            Ok(None) => Chunk::End,
            Ok(Some(Err(_))) => break,
            Err(_) => {
                stalled = true;
                break;
            }
        };
        let last = matches!(chunk, Chunk::End);
        // An error here means that the thread stopped; it says why.
        if tx.send(chunk).await.is_err() || last {
            break;
        }
    }
    drop(tx);
    let stored = store
        .await
        .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if stalled {
        return Err(error_response(
            StatusCode::REQUEST_TIMEOUT,
            "nothing arrived for a while; send the file again",
        ));
    }
    let track = stored?;
    Ok((StatusCode::CREATED, Json(UploadedView { track })))
}

/// DELETE /api/v1/library/uploads/{name} - Delete an uploaded file
pub async fn delete_upload(
    State(state): State<AppState>,
    UrlPath(name): UrlPath<String>,
) -> Result<StatusCode, ApiError> {
    let path = format!("{UPLOADS}/{name}");
    if !paths::is_plain_name(&name) {
        return Err(path_error(PathError::Invalid(path)));
    }
    let snap = state.engine.read().await.audio().snapshot();
    let playing = snap.state != PlayState::Stopped;
    let queued = state
        .queue
        .view()
        .items
        .iter()
        .any(|i| i.library.as_deref() == Some(path.as_str()));
    if let Some(name) = state.playlists.with(&path) {
        return Err(error_response(
            StatusCode::CONFLICT,
            format!("it is in the playlist {name:?}; take it out first"),
        ));
    }
    on_disk(&state, move |l| {
        let file = l.track(&path).map_err(path_error)?;
        if queued || (playing && same_file(snap.file.as_deref(), &file)) {
            return Err(error_response(
                StatusCode::CONFLICT,
                "it is playing or in the queue; take it out first",
            ));
        }
        std::fs::remove_file(&file)
            .map_err(|e| error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        l.index.forget(&file);
        Ok(StatusCode::NO_CONTENT)
    })
    .await?
}

/// GET /api/v1/library/folders - The library's folders and upload settings
pub async fn get_settings(State(state): State<AppState>) -> Result<Json<SettingsView>, ApiError> {
    on_disk(&state, |l| l.settings_view()).await.map(Json)
}

#[derive(Deserialize)]
pub struct AddFolderRequest {
    /// A full path on the daemon's computer.
    path: String,
    /// What to call it; the folder's own name if left out.
    name: Option<String>,
}

/// POST /api/v1/library/folders - Add a folder of the daemon's computer
pub async fn add_folder(
    State(state): State<AppState>,
    Json(req): Json<AddFolderRequest>,
) -> Result<(StatusCode, Json<LibraryFolder>), ApiError> {
    let folder = on_disk(&state, move |l| {
        let folder = l.add_folder(&req.path, req.name)?;
        l.scan();
        Ok::<_, ApiError>(folder)
    })
    .await??;
    remember(&state).await;
    Ok((StatusCode::CREATED, Json(folder)))
}

/// DELETE /api/v1/library/folders/{id} - Take a folder out of the library
///
/// Its files stay where they are.
pub async fn remove_folder(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
) -> Result<StatusCode, ApiError> {
    let found = on_disk(&state, {
        let id = id.clone();
        move |l| {
            let before = l.lock().folders.len();
            l.lock().folders.retain(|f| f.id != id);
            let found = l.lock().folders.len() < before;
            if found {
                l.scan();
            }
            found
        }
    })
    .await?;
    if !found {
        return Err(error_response(
            StatusCode::NOT_FOUND,
            format!("no library folder {id:?}"),
        ));
    }
    remember(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /library/uploads` body; what is left out stays as it is.
#[derive(Deserialize)]
pub struct UploadsRequest {
    enabled: Option<bool>,
    max_file_mb: Option<u32>,
    max_total_mb: Option<u32>,
    keep_days: Option<u32>,
}

/// POST /api/v1/library/uploads - Change how uploads are kept
pub async fn set_uploads(
    State(state): State<AppState>,
    Json(req): Json<UploadsRequest>,
) -> Result<Json<SettingsView>, ApiError> {
    {
        let mut cfg = state.library.lock();
        let old = cfg.uploads.clone();
        let new = UploadSettings {
            enabled: req.enabled.unwrap_or(old.enabled),
            max_file_mb: req.max_file_mb.unwrap_or(old.max_file_mb),
            max_total_mb: req.max_total_mb.unwrap_or(old.max_total_mb),
            keep_days: req.keep_days.unwrap_or(old.keep_days),
            dir: old.dir,
        };
        new.check()
            .map_err(|e| error_response(StatusCode::BAD_REQUEST, e))?;
        cfg.uploads = new;
    }
    remember(&state).await;
    clean_up(&state).await;
    get_settings(State(state)).await
}

/// POST /api/v1/library/rescan - Read the tags of new and changed files
pub async fn rescan(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    on_disk(&state, |l| l.scan()).await?;
    Ok(StatusCode::ACCEPTED)
}
