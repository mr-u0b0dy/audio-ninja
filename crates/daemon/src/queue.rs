// SPDX-License-Identifier: Apache-2.0

//! The play queue: files and stream URLs played one after another.
//!
//! - `GET /api/v1/queue`: the items and which one is current.
//! - `POST /api/v1/queue`: add a file (`file`) or a URL (`url`), at the end
//!   or at `position`.
//! - `DELETE /api/v1/queue`: clear it. `DELETE /api/v1/queue/{id}`: remove
//!   one item.
//! - `POST /api/v1/queue/move`: move an item to another position.
//! - `POST /api/v1/queue/play`, `/next`, `/previous`: load and play an item.
//!
//! When an item that the queue loaded plays to its end, the queue loads and
//! plays the next one (a watcher task, started the first time the queue
//! plays something). It skips what can't be loaded, and so does `/next`.
//! Anything loaded another way (`load-file`, `load-url`)
//! is left alone. The queue is kept in the setup file (`[queue]`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use crate::AppState;

/// How often the watcher looks for the end of a track.
const WATCH_INTERVAL: Duration = Duration::from_millis(100);
/// Largest queue accepted.
pub const MAX_ITEMS: usize = 10_000;

/// One queued file or URL.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueueItem {
    pub id: String,
    /// A file on the daemon's computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// An HTTP(S) or Icecast stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A track in the music library, by its library path. Checked again
    /// when it plays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// A name to show, if the client gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The queue as saved in the setup file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueConfig {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<QueueItem>,
    /// The current item's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
}

impl QueueConfig {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.current.is_none()
    }
}

#[derive(Default)]
struct Inner {
    items: Vec<QueueItem>,
    current: Option<usize>,
    /// The engine's `load_seq` and `track_ends` when the queue loaded the
    /// current item; `None` once something else is loaded.
    loaded: Option<(u64, u64)>,
    /// The title of the item the queue loaded last, and its `load_seq`.
    named: Option<(u64, String)>,
}

/// The queue, shared by the API and the watcher.
#[derive(Default)]
pub struct PlayQueue {
    inner: Mutex<Inner>,
    watching: AtomicBool,
}

/// What `GET /queue` and the `queue` event show.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QueueView {
    pub items: Vec<QueueItem>,
    pub current: Option<String>,
    pub current_index: Option<usize>,
}

impl PlayQueue {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn view(&self) -> QueueView {
        let q = self.lock();
        QueueView {
            items: q.items.clone(),
            current: q.current.and_then(|i| q.items.get(i)).map(|i| i.id.clone()),
            current_index: q.current,
        }
    }

    /// The title of the item that load `load_seq` of the engine loaded.
    pub fn title_of(&self, load_seq: u64) -> Option<String> {
        let q = self.lock();
        let (seq, title) = q.named.as_ref()?;
        (*seq == load_seq).then(|| title.clone())
    }

    pub fn config(&self) -> QueueConfig {
        let v = self.view();
        QueueConfig {
            items: v.items,
            current: v.current,
        }
    }

    /// Replace the contents with a saved queue (nothing is loaded).
    pub fn restore(&self, cfg: &QueueConfig) {
        let mut q = self.lock();
        q.items = cfg.items.iter().take(MAX_ITEMS).cloned().collect();
        q.current = cfg
            .current
            .as_ref()
            .and_then(|id| q.items.iter().position(|i| &i.id == id));
        q.loaded = None;
    }

    pub fn add(&self, item: QueueItem, position: Option<usize>) -> Result<(), String> {
        let mut q = self.lock();
        if q.items.len() >= MAX_ITEMS {
            return Err(format!("the queue holds at most {MAX_ITEMS} items"));
        }
        let at = position.unwrap_or(q.items.len()).min(q.items.len());
        q.items.insert(at, item);
        if let Some(c) = q.current.as_mut() {
            if at <= *c {
                *c += 1;
            }
        }
        Ok(())
    }

    /// Add `items` in order, or none of them if they don't all fit.
    fn add_all(&self, items: &[QueueItem], position: Option<usize>) -> Result<(), String> {
        let mut q = self.lock();
        if q.items.len() + items.len() > MAX_ITEMS {
            return Err(format!("the queue holds at most {MAX_ITEMS} items"));
        }
        let at = position.unwrap_or(q.items.len()).min(q.items.len());
        q.items.splice(at..at, items.iter().cloned());
        if let Some(c) = q.current.as_mut() {
            if at <= *c {
                *c += items.len();
            }
        }
        Ok(())
    }

    /// Remove an item. Removing the current one leaves nothing current (what
    /// is playing plays on, and the queue does not move on from it).
    pub fn remove(&self, id: &str) -> bool {
        let mut q = self.lock();
        let Some(at) = q.items.iter().position(|i| i.id == id) else {
            return false;
        };
        q.items.remove(at);
        match q.current {
            Some(c) if c == at => {
                q.current = None;
                q.loaded = None;
            }
            Some(c) if c > at => q.current = Some(c - 1),
            _ => {}
        }
        true
    }

    pub fn clear(&self) {
        let mut q = self.lock();
        let named = q.named.take();
        *q = Inner {
            named,
            ..Inner::default()
        };
    }

    /// Move an item to `to` (clamped to the end).
    pub fn move_item(&self, id: &str, to: usize) -> bool {
        let mut q = self.lock();
        let Some(from) = q.items.iter().position(|i| i.id == id) else {
            return false;
        };
        let current_id = q.current.and_then(|c| q.items.get(c)).map(|i| i.id.clone());
        let item = q.items.remove(from);
        let to = to.min(q.items.len());
        q.items.insert(to, item);
        q.current = current_id.and_then(|id| q.items.iter().position(|i| i.id == id));
        true
    }

    /// Whether the queue loaded what is loaded, going by the engine's
    /// `load_seq`.
    pub fn loaded(&self, load_seq: u64) -> bool {
        self.lock().loaded.is_some_and(|(seq, _)| seq == load_seq)
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        self.lock().items.iter().position(|i| i.id == id)
    }

    fn item(&self, index: usize) -> Option<QueueItem> {
        self.lock().items.get(index).cloned()
    }

    fn current(&self) -> Option<usize> {
        self.lock().current
    }

    fn len(&self) -> usize {
        self.lock().items.len()
    }
}

/// Load the item at `index` and play it.
pub async fn play_index(state: &AppState, index: usize) -> Result<QueueItem, String> {
    let item = load_index(state, index).await?;
    start(state).await?;
    Ok(item)
}

/// Why [`play_from`] played nothing.
struct Stuck {
    /// The last item it tried; `None` if something else was loaded meanwhile.
    tried: Option<String>,
    error: String,
}

/// Play the item at `index`, or the first one after it that can be loaded.
async fn play_from(state: &AppState, index: usize) -> Result<QueueItem, Stuck> {
    let audio = state.engine.read().await.audio();
    let loads = audio.snapshot().load_seq;
    let mut stuck = Stuck {
        tried: None,
        error: format!("the queue has no item {index}"),
    };
    let mut at = index;
    while let Some(QueueItem { id, .. }) = state.queue.item(at) {
        match load_index(state, at).await {
            Ok(item) => {
                return start(state).await.map(|()| item).map_err(|error| Stuck {
                    tried: Some(id),
                    error,
                })
            }
            Err(error) => {
                tracing::warn!("queue: skipped item {at}: {error}");
                stuck.error = error;
            }
        }
        // A dead address takes a while: somebody may have loaded another
        // title or changed the queue.
        if audio.snapshot().load_seq != loads {
            stuck.tried = None;
            break;
        }
        at = state.queue.index_of(&id).map_or(at, |i| i + 1);
        stuck.tried = Some(id);
    }
    Err(stuck)
}

/// Load the item at `index` and make it the current one.
async fn load_index(state: &AppState, index: usize) -> Result<QueueItem, String> {
    let item = state
        .queue
        .item(index)
        .ok_or_else(|| format!("the queue has no item {index}"))?;
    let audio = state.engine.read().await.audio();
    if item.file.is_some() || item.library.is_some() {
        let source = item.clone();
        let library = state.library.clone();
        let a = audio.clone();
        tokio::task::spawn_blocking(move || match (source.library, source.file) {
            (Some(path), _) => a.load(library.track(&path).map_err(|e| e.to_string())?),
            (None, file) => crate::engine::load_audio_file(&a, &file.unwrap_or_default(), None),
        })
        .await
        .map_err(|e| e.to_string())??;
        state
            .engine
            .write()
            .await
            .set_transport_mode(crate::engine::TransportMode::FilePlayback);
    } else if let Some(url) = &item.url {
        crate::netstream::load_url(state, url, audio_ninja::netstream::DEFAULT_BUFFER_MS).await?;
    } else {
        return Err("the item has neither a file nor a URL".into());
    }
    let snap = audio.snapshot();
    {
        let mut q = state.queue.lock();
        // The item may have moved while it loaded.
        q.current = q.items.iter().position(|i| i.id == item.id);
        q.loaded = q.current.map(|_| (snap.load_seq, snap.track_ends));
        q.named = item.title.clone().map(|t| (snap.load_seq, t));
    }
    Ok(item)
}

/// Play what was just loaded, and follow it.
async fn start(state: &AppState) -> Result<(), String> {
    let audio = state.engine.read().await.audio();
    tokio::task::spawn_blocking(move || audio.play())
        .await
        .map_err(|e| e.to_string())??;
    ensure_watcher(state);
    remember(state).await;
    Ok(())
}

/// Add several items at once, at the end or at `position`.
pub async fn add_all(
    state: &AppState,
    items: &[QueueItem],
    position: Option<usize>,
) -> Result<(), String> {
    state.queue.add_all(items, position)?;
    remember(state).await;
    Ok(())
}

/// Play the item called `id`.
pub async fn play_item(state: &AppState, id: &str) -> Result<QueueItem, String> {
    let index = state
        .queue
        .index_of(id)
        .ok_or_else(|| format!("no queue item {id}"))?;
    play_index(state, index).await
}

/// Save the queue and tell event clients.
async fn remember(state: &AppState) {
    let cfg = state.queue.config();
    state.remember(move |c| c.queue = cfg).await;
}

fn ensure_watcher(state: &AppState) {
    if state
        .queue
        .watching
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        tokio::spawn(watch(state.clone()));
    }
}

/// Move on when a queue item plays to its end.
async fn watch(state: AppState) {
    let mut tick = tokio::time::interval(WATCH_INTERVAL);
    loop {
        tick.tick().await;
        let snap = state.engine.read().await.audio().snapshot();
        let next = {
            let mut q = state.queue.lock();
            match q.loaded {
                Some((seq, _)) if seq != snap.load_seq => {
                    // Something else was loaded.
                    q.loaded = None;
                    None
                }
                Some((_, ends)) if snap.track_ends > ends => {
                    q.loaded = None;
                    q.current.map(|c| c + 1)
                }
                _ => None,
            }
        };
        let Some(next) = next else { continue };
        if next < state.queue.len() {
            if let Err(Stuck { tried, error }) = play_from(&state, next).await {
                tracing::warn!("queue: stopped: {error}");
                if let Some(at) = tried.and_then(|id| state.queue.index_of(&id)) {
                    state.queue.lock().current = Some(at);
                    remember(&state).await;
                }
            }
        } else {
            // The end of the queue: the last item stays current.
            state.events.nudge();
        }
    }
}

// ===== API =====

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

#[derive(Deserialize)]
pub struct AddRequest {
    pub file: Option<String>,
    pub url: Option<String>,
    pub title: Option<String>,
    /// Where to insert it (0 = first); the end if left out.
    pub position: Option<usize>,
}

#[derive(Deserialize)]
pub struct MoveRequest {
    pub id: String,
    pub to: usize,
}

#[derive(Deserialize, Default)]
pub struct PlayRequest {
    /// The item to play; the current one (or the first) if left out.
    pub id: Option<String>,
}

/// GET /api/v1/queue
pub async fn get_queue(State(state): State<AppState>) -> Json<QueueView> {
    Json(state.queue.view())
}

/// POST /api/v1/queue - Add a file or URL
pub async fn add(
    State(state): State<AppState>,
    Json(req): Json<AddRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let (file, url) = match (req.file, req.url) {
        (Some(f), None) if !f.trim().is_empty() => (Some(f), None),
        (None, Some(u)) => {
            crate::netstream::check_url(&u).map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
            (None, Some(u))
        }
        _ => return Err(error(StatusCode::BAD_REQUEST, "give either file or url")),
    };
    let item = QueueItem {
        id: uuid::Uuid::new_v4().to_string(),
        file,
        url,
        library: None,
        title: req.title.filter(|t| !t.trim().is_empty()),
    };
    state
        .queue
        .add(item.clone(), req.position)
        .map_err(|e| error(StatusCode::CONFLICT, e))?;
    remember(&state).await;
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "item": item, "queue": state.queue.view() })),
    ))
}

/// DELETE /api/v1/queue - Clear the queue
pub async fn clear(State(state): State<AppState>) -> Json<QueueView> {
    state.queue.clear();
    remember(&state).await;
    Json(state.queue.view())
}

/// DELETE /api/v1/queue/{id}
pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<QueueView>, ApiError> {
    if !state.queue.remove(&id) {
        return Err(error(StatusCode::NOT_FOUND, format!("no queue item {id}")));
    }
    remember(&state).await;
    Ok(Json(state.queue.view()))
}

/// POST /api/v1/queue/move
pub async fn move_item(
    State(state): State<AppState>,
    Json(req): Json<MoveRequest>,
) -> Result<Json<QueueView>, ApiError> {
    if !state.queue.move_item(&req.id, req.to) {
        return Err(error(
            StatusCode::NOT_FOUND,
            format!("no queue item {}", req.id),
        ));
    }
    remember(&state).await;
    Ok(Json(state.queue.view()))
}

fn report(
    state: &AppState,
    played: Result<QueueItem, String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let item = played.map_err(|e| error(StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(serde_json::json!({
        "playing": item,
        "queue": state.queue.view(),
    })))
}

/// POST /api/v1/queue/play - Play an item (the current or first by default)
pub async fn play(
    State(state): State<AppState>,
    body: Option<Json<PlayRequest>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    let index = match &req.id {
        Some(id) => state
            .queue
            .index_of(id)
            .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no queue item {id}")))?,
        None => state.queue.current().unwrap_or(0),
    };
    if index >= state.queue.len() {
        return Err(error(StatusCode::CONFLICT, "the queue is empty"));
    }
    report(&state, play_index(&state, index).await)
}

/// POST /api/v1/queue/next - The next item that can be loaded
pub async fn next(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let index = state.queue.current().map_or(0, |c| c + 1);
    if index >= state.queue.len() {
        return Err(error(StatusCode::CONFLICT, "there is no next item"));
    }
    report(&state, play_from(&state, index).await.map_err(|s| s.error))
}

/// POST /api/v1/queue/previous - The item before the current one (the
/// first item plays again from its start)
pub async fn previous(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    if state.queue.len() == 0 {
        return Err(error(StatusCode::CONFLICT, "the queue is empty"));
    }
    let index = state.queue.current().map_or(0, |c| c.saturating_sub(1));
    report(&state, play_index(&state, index).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> QueueItem {
        QueueItem {
            id: id.into(),
            file: Some(format!("{id}.flac")),
            url: None,
            library: None,
            title: None,
        }
    }

    fn ids(q: &PlayQueue) -> Vec<String> {
        q.view().items.into_iter().map(|i| i.id).collect()
    }

    #[test]
    fn add_insert_move_remove_keep_the_current_item() {
        let q = PlayQueue::default();
        for id in ["a", "b", "c"] {
            q.add(item(id), None).unwrap();
        }
        q.lock().current = Some(1); // b
        q.add(item("x"), Some(0)).unwrap();
        assert_eq!(ids(&q), ["x", "a", "b", "c"]);
        assert_eq!(q.view().current.as_deref(), Some("b"));

        assert!(q.move_item("b", 0));
        assert_eq!(ids(&q), ["b", "x", "a", "c"]);
        assert_eq!(q.view().current_index, Some(0));

        assert!(q.move_item("x", 99));
        assert_eq!(ids(&q), ["b", "a", "c", "x"]);

        assert!(q.remove("a"));
        assert_eq!(q.view().current.as_deref(), Some("b"));
        assert!(q.remove("b"));
        assert_eq!(q.view().current, None);
        q.lock().current = Some(1); // x
        q.add_all(&[item("m"), item("n")], Some(1)).unwrap();
        assert_eq!(ids(&q), ["c", "m", "n", "x"]);
        assert_eq!(q.view().current.as_deref(), Some("x"));
        assert!(!q.remove("nope"));
        assert!(!q.move_item("nope", 0));
    }

    #[test]
    fn config_round_trip() {
        let q = PlayQueue::default();
        q.add(item("a"), None).unwrap();
        q.add(item("b"), None).unwrap();
        q.lock().current = Some(1);
        let cfg = q.config();
        assert_eq!(cfg.current.as_deref(), Some("b"));

        let r = PlayQueue::default();
        r.restore(&cfg);
        assert_eq!(r.view(), q.view());

        // A current id that is no longer queued is dropped.
        r.restore(&QueueConfig {
            items: vec![item("a")],
            current: Some("gone".into()),
        });
        assert_eq!(r.view().current, None);
    }
}
