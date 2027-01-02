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
//! - `POST /api/v1/queue/mode`: turn shuffle on or off, and set what repeats.
//!
//! The items are always in the order they play. Shuffle therefore moves them:
//! it mixes what comes after the current item, and remembers the order they
//! had (`Inner::unshuffled`), which comes back when it is turned off.
//!
//! Shortly before an item that the queue loaded ends, the queue opens the next
//! one and gives it to the engine, which plays one into the other without a
//! pause (`queue/ahead.rs`; a watcher task, started the first time the queue plays
//! something). Where that can't be done, it loads and plays the next one once
//! the item has ended. It skips what can't be loaded, and so does `/next`.
//! Anything loaded another way (`load-file`, `load-url`)
//! is left alone. The queue is kept in the setup file (`[queue]`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::audio_engine::{EngineSnapshot, Followed};
use crate::AppState;

mod ahead;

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

impl QueueItem {
    /// A new item for exactly one of `file` and `url`.
    pub fn new(
        file: Option<String>,
        url: Option<String>,
        title: Option<String>,
    ) -> Result<Self, String> {
        let (file, url) = match (file, url) {
            (Some(f), None) if !f.trim().is_empty() => (Some(f), None),
            (None, Some(u)) => {
                crate::netstream::check_url(&u)?;
                (None, Some(u))
            }
            _ => return Err("give either file or url".into()),
        };
        Ok(Self {
            id: new_id(),
            file,
            url,
            library: None,
            title: title.filter(|t| !t.trim().is_empty()),
        })
    }

    /// The same title again, as an item of its own.
    pub fn copy(&self) -> Self {
        Self {
            id: new_id(),
            ..self.clone()
        }
    }
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// What plays again by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Off,
    /// The queue starts over after its last item.
    All,
    /// The current item, until somebody picks another.
    One,
}

impl Repeat {
    fn is_off(&self) -> bool {
        *self == Repeat::Off
    }

    pub fn name(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }
}

/// The queue as saved in the setup file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueConfig {
    /// The current item's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    #[serde(skip_serializing_if = "Repeat::is_off")]
    pub repeat: Repeat,
    /// The items are mixed; files without it load with the order they have.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shuffle: bool,
    /// The ids in the order from before that, while shuffled.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unshuffled: Vec<String>,
    /// In the order they play.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<QueueItem>,
}

impl QueueConfig {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Default)]
struct Inner {
    /// In the order they play.
    items: Vec<QueueItem>,
    current: Option<usize>,
    repeat: Repeat,
    /// While shuffled: the ids of all items in the order they come back to.
    unshuffled: Option<Vec<String>>,
    /// The engine's `load_seq` and `track_ends` when the queue loaded the
    /// current item; `None` once something else is loaded.
    loaded: Option<(u64, u64)>,
    /// The title of the item the queue loaded last, and its `load_seq`.
    named: Option<(u64, String)>,
    /// While shuffled: the item that the next round begins with, chosen
    /// before this one has ended.
    round_first: Option<String>,
    /// Items that couldn't be opened while the current one plays.
    broken: HashSet<String>,
    /// The engine's `load_seq` when an item last followed without a pause, as
    /// far as the queue has seen.
    seen: u64,
}

/// What [`PlayQueue::catch_up`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Nothing,
    /// The next item follows without a pause, and is the current one now.
    Moved,
    /// So does the current one: it repeats.
    Again,
    /// An item has followed that should not have: the queue was changed after
    /// it was decoded and before it was heard.
    Unwanted,
}

/// The item that plays after the current one.
#[derive(Clone, Debug, PartialEq)]
struct Coming {
    item: QueueItem,
    /// It begins another round.
    round: bool,
}

impl Inner {
    /// Put `items` in at `at`. Several are mixed if the queue is shuffled.
    fn insert(&mut self, mut items: Vec<QueueItem>, at: Option<usize>) -> Vec<QueueItem> {
        let at = at.unwrap_or(self.items.len()).min(self.items.len());
        if let Some(order) = self.unshuffled.as_mut() {
            // After the same item as in the mix; at its end, at the end.
            let place = if at == self.items.len() {
                order.len()
            } else {
                let after = at.checked_sub(1).map(|i| &self.items[i].id);
                order
                    .iter()
                    .position(|id| Some(id) == after)
                    .map_or(0, |i| i + 1)
            };
            order.splice(place..place, items.iter().map(|i| i.id.clone()));
            fastrand::shuffle(&mut items);
        }
        self.items.splice(at..at, items.iter().cloned());
        if let Some(c) = self.current.as_mut() {
            if at <= *c {
                *c += items.len();
            }
        }
        items
    }

    /// Put the current item's index right after the items moved.
    fn follow(&mut self, current: Option<String>) {
        self.current = current.and_then(|id| self.items.iter().position(|i| i.id == id));
    }

    fn current_id(&self) -> Option<String> {
        Some(self.items.get(self.current?)?.id.clone())
    }

    fn set_shuffle(&mut self, on: bool) {
        if on == self.unshuffled.is_some() {
            return;
        }
        let current = self.current_id();
        if let Some(order) = self.unshuffled.take() {
            let place: HashMap<String, usize> = order
                .into_iter()
                .enumerate()
                .map(|(i, id)| (id, i))
                .collect();
            self.items
                .sort_by_key(|i| place.get(&i.id).copied().unwrap_or(usize::MAX));
            self.follow(current);
            return;
        }
        self.unshuffled = Some(self.items.iter().map(|i| i.id.clone()).collect());
        let next = self.current.map_or(0, |c| c + 1);
        if next >= self.items.len() && self.loaded.is_none() {
            // The queue has ended: mix all of it, to be played again.
            self.current = None;
            fastrand::shuffle(&mut self.items);
        } else {
            fastrand::shuffle(&mut self.items[next..]);
        }
    }

    /// Begin another round with the first item, in a new mix if shuffled.
    /// False if the queue doesn't start over.
    fn start_over(&mut self) -> bool {
        if self.repeat != Repeat::All || self.items.is_empty() {
            return false;
        }
        if self.unshuffled.is_some() {
            let current = self.current_id();
            fastrand::shuffle(&mut self.items);
            let first = self.round_first.take();
            let first = first.and_then(|id| self.items.iter().position(|i| i.id == id));
            let last = self.items.len() - 1;
            if let Some(first) = first {
                self.items.swap(0, first);
            } else if Some(&self.items[0].id) == current.as_ref() && last > 0 {
                // Not the one that has just played.
                self.items.swap(0, fastrand::usize(1..=last));
            }
            self.follow(current);
        }
        true
    }

    /// Where to go on when the current item has played to its end. The index
    /// after the last item stands for another round.
    fn after_end(&self) -> Option<usize> {
        let c = self.current?;
        match self.repeat {
            Repeat::One => Some(c),
            Repeat::All => Some(c + 1),
            Repeat::Off => (c + 1 < self.items.len()).then_some(c + 1),
        }
    }

    /// What plays when the current item has ended, leaving out what can't be
    /// opened.
    fn coming(&mut self) -> Option<Coming> {
        let c = self.current?;
        let fine = |i: &usize| !self.broken.contains(&self.items[*i].id);
        let rest = match self.repeat {
            Repeat::One => c..c + 1,
            _ => c + 1..self.items.len(),
        };
        let (at, round) = if let Some(at) = rest.into_iter().find(fine) {
            (at, false)
        } else if self.repeat != Repeat::All {
            return None;
        } else if self.unshuffled.is_none() {
            ((0..=c).find(fine)?, true)
        } else {
            let first = self.round_first.as_ref();
            let chosen = first.and_then(|id| self.items.iter().position(|i| i.id == *id));
            let others = (0..self.items.len()).filter(fine).filter(|i| *i != c);
            let others: Vec<usize> = others.collect();
            let at = chosen
                .filter(fine)
                .or_else(|| fastrand::choice(others))
                .or_else(|| Some(c).filter(fine))?;
            (at, true)
        };
        let item = self.items[at].clone();
        if round && self.unshuffled.is_some() {
            self.round_first = Some(item.id.clone());
        }
        Some(Coming { item, round })
    }

    /// `next` has followed the current item without a pause.
    fn advance(&mut self, next: Coming, began: &Followed) {
        if next.round {
            self.start_over();
        }
        self.follow(Some(next.item.id));
        self.broken.clear();
        self.loaded = Some((began.load_seq, began.track_ends));
        self.named = next.item.title.map(|t| (began.load_seq, t));
    }
}

/// The queue, shared by the API and the watcher.
#[derive(Default)]
pub struct PlayQueue {
    inner: Mutex<Inner>,
    watching: AtomicBool,
    /// The watcher should look at once: the queue has changed.
    changed: Notify,
}

/// What `GET /queue` and the `queue` event show.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QueueView {
    /// In the order they play.
    pub items: Vec<QueueItem>,
    pub current: Option<String>,
    pub current_index: Option<usize>,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl PlayQueue {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn view(&self) -> QueueView {
        let q = self.lock();
        QueueView {
            items: q.items.clone(),
            current: q.current_id(),
            current_index: q.current,
            shuffle: q.unshuffled.is_some(),
            repeat: q.repeat,
        }
    }

    /// The items in the order from before they were mixed.
    pub fn unshuffled(&self) -> Vec<QueueItem> {
        let mut q = self.lock().clone();
        q.set_shuffle(false);
        q.items
    }

    /// Whether items are mixed, and what repeats.
    pub fn mode(&self) -> (bool, Repeat) {
        let q = self.lock();
        (q.unshuffled.is_some(), q.repeat)
    }

    /// What is left out stays as it is.
    pub fn set_mode(&self, shuffle: Option<bool>, repeat: Option<Repeat>) {
        let mut q = self.lock();
        if let Some(on) = shuffle {
            q.set_shuffle(on);
        }
        if let Some(repeat) = repeat {
            q.repeat = repeat;
        }
    }

    /// See whether the engine has gone on to the next item.
    fn catch_up(&self, snap: &EngineSnapshot) -> Found {
        let mut q = self.lock();
        let Some(began) = just_followed(snap).filter(|b| b.load_seq > q.seen) else {
            return Found::Nothing;
        };
        match q.loaded {
            // The queue has loaded something else since.
            Some((seq, _)) if seq > began.load_seq => return Found::Nothing,
            None => return Found::Unwanted,
            Some(_) => {}
        }
        match q.coming() {
            Some(next) if next.item.id == began.id => {
                q.seen = began.load_seq;
                let before = q.current;
                q.advance(next, began);
                if q.current == before {
                    Found::Again
                } else {
                    Found::Moved
                }
            }
            _ => Found::Unwanted,
        }
    }

    /// The title that the item which is heard was given, if the queue plays it.
    pub fn title_of(&self, snap: &EngineSnapshot) -> Option<String> {
        let q = self.lock();
        match (&q.named, just_followed(snap)) {
            (Some((seq, title)), _) if *seq == snap.load_seq => Some(title.clone()),
            (_, Some(began)) => q.items.iter().find(|i| i.id == began.id)?.title.clone(),
            _ => None,
        }
    }

    pub fn config(&self) -> QueueConfig {
        let q = self.lock();
        QueueConfig {
            items: q.items.clone(),
            current: q.current_id(),
            repeat: q.repeat,
            shuffle: q.unshuffled.is_some(),
            unshuffled: q.unshuffled.clone().unwrap_or_default(),
        }
    }

    /// Replace the contents with a saved queue (nothing is loaded).
    pub fn restore(&self, cfg: &QueueConfig) {
        let mut q = self.lock();
        q.items = cfg.items.iter().take(MAX_ITEMS).cloned().collect();
        q.follow(cfg.current.clone());
        q.repeat = cfg.repeat;
        // An edited file may not name every item, or some that are gone.
        q.unshuffled = cfg.shuffle.then(|| {
            let mut left: HashSet<&String> = q.items.iter().map(|i| &i.id).collect();
            let named = cfg.unshuffled.iter().filter(|id| left.remove(id));
            let mut order: Vec<String> = named.cloned().collect();
            let rest = q.items.iter().filter(|i| left.remove(&i.id));
            order.extend(rest.map(|i| i.id.clone()));
            order
        });
        q.loaded = None;
    }

    pub fn add(&self, item: QueueItem, position: Option<usize>) -> Result<(), String> {
        self.add_all(vec![item], position).map(drop)
    }

    /// Add `items`, or none of them if they don't all fit. In order, or mixed
    /// if the queue is shuffled: the answer has them as they will play.
    fn add_all(
        &self,
        items: Vec<QueueItem>,
        position: Option<usize>,
    ) -> Result<Vec<QueueItem>, String> {
        let mut q = self.lock();
        if q.items.len() + items.len() > MAX_ITEMS {
            return Err(format!("the queue holds at most {MAX_ITEMS} items"));
        }
        Ok(q.insert(items, position))
    }

    /// Put `items` in place of what is queued, to begin with the one called
    /// `first` or else with the first. Returns where that is, and what was
    /// there, for [`PlayQueue::put_back`].
    fn replace(&self, items: Vec<QueueItem>, first: Option<&str>) -> (usize, Before) {
        let mut q = self.lock();
        let new = Inner {
            repeat: q.repeat,
            named: q.named.clone(),
            seen: q.seen,
            ..Inner::default()
        };
        let shuffled = q.unshuffled.is_some();
        let before = std::mem::replace(&mut *q, new);
        q.items = items;
        let find = |q: &Inner| first.and_then(|id| q.items.iter().position(|i| i.id == id));
        if shuffled {
            q.set_shuffle(true);
            if let Some(at) = find(&q) {
                q.items.swap(0, at);
            }
        }
        (find(&q).unwrap_or(0), Before(before))
    }

    fn put_back(&self, Before(before): Before) {
        *self.lock() = before;
    }

    /// Remove an item. Removing the current one leaves nothing current (what
    /// is playing plays on, and the queue does not move on from it).
    pub fn remove(&self, id: &str) -> bool {
        let mut q = self.lock();
        let Some(at) = q.items.iter().position(|i| i.id == id) else {
            return false;
        };
        q.items.remove(at);
        if let Some(order) = q.unshuffled.as_mut() {
            order.retain(|o| o != id);
        }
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

    /// Shuffle and repeat stay as they are.
    pub fn clear(&self) {
        self.replace(Vec::new(), None);
    }

    /// Move an item to `to` (clamped to the end).
    pub fn move_item(&self, id: &str, to: usize) -> bool {
        let mut q = self.lock();
        let Some(from) = q.items.iter().position(|i| i.id == id) else {
            return false;
        };
        let current = q.current_id();
        let item = q.items.remove(from);
        let to = to.min(q.items.len());
        q.items.insert(to, item);
        q.follow(current);
        true
    }

    /// Whether what is heard comes from the queue.
    pub fn plays(&self, snap: &EngineSnapshot) -> bool {
        self.lock()
            .loaded
            .is_some_and(|(seq, _)| seq == snap.load_seq || just_followed(snap).is_some())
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

/// What the engine plays followed without a pause, which the watcher may not
/// have seen yet.
fn just_followed(snap: &EngineSnapshot) -> Option<&Followed> {
    let began = snap.followed.as_ref()?;
    (began.load_seq == snap.load_seq).then_some(began)
}

/// A queue that was replaced.
struct Before(Inner);

/// Load the item at `index` and play it.
pub async fn play_index(state: &AppState, index: usize) -> Result<QueueItem, String> {
    let (item, moved) = load_index(state, index).await?;
    start(state, moved).await?;
    Ok(item)
}

/// Put `items` in place of the queue and play them, from the one called
/// `first` on if it is given. If none can be loaded, the queue stays.
pub async fn play_instead(
    state: &AppState,
    items: Vec<QueueItem>,
    first: Option<&str>,
) -> Result<QueueItem, String> {
    let audio = state.engine.read().await.audio();
    let loads = audio.snapshot().load_seq;
    let (index, before) = state.queue.replace(items, first);
    let played = play_from(state, index).await;
    if played.is_err() && audio.snapshot().load_seq == loads {
        state.queue.put_back(before);
    }
    remember(state).await;
    played.map_err(|stuck| stuck.error)
}

/// Why [`play_from`] played nothing.
struct Stuck {
    /// The last item it tried; `None` if something else was loaded meanwhile.
    tried: Option<String>,
    error: String,
}

/// Play the item at `index`, or the first one after it that can be loaded. At
/// the end of a queue that repeats, that goes on with another round.
async fn play_from(state: &AppState, index: usize) -> Result<QueueItem, Stuck> {
    let audio = state.engine.read().await.audio();
    let loads = audio.snapshot().load_seq;
    let mut stuck = Stuck {
        tried: None,
        error: format!("the queue has no item {index}"),
    };
    // Each item gets one try: with two rounds, all have had theirs.
    let mut tried = HashSet::new();
    let mut another_round = true;
    let mut at = index;
    loop {
        let Some(QueueItem { id, .. }) = state.queue.item(at) else {
            if !std::mem::take(&mut another_round) || !state.queue.lock().start_over() {
                break;
            }
            at = 0;
            continue;
        };
        if !tried.insert(id.clone()) {
            at += 1;
            continue;
        }
        match load_index(state, at).await {
            Ok((item, moved)) => {
                return start(state, moved)
                    .await
                    .map(|()| item)
                    .map_err(|error| Stuck {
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

/// Load the item at `index` and make it the current one. Also says whether
/// another one was that before.
async fn load_index(state: &AppState, index: usize) -> Result<(QueueItem, bool), String> {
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
    } else if let Some(url) = &item.url {
        crate::netstream::load_url(state, url, audio_ninja::netstream::DEFAULT_BUFFER_MS).await?;
    } else {
        return Err("the item has neither a file nor a URL".into());
    }
    let snap = audio.snapshot();
    let moved = {
        let mut q = state.queue.lock();
        let before = q.current;
        // The item may have moved while it loaded.
        q.current = q.items.iter().position(|i| i.id == item.id);
        q.loaded = q.current.map(|_| (snap.load_seq, snap.track_ends));
        q.named = item.title.clone().map(|t| (snap.load_seq, t));
        q.broken.clear();
        q.current != before
    };
    Ok((item, moved))
}

/// Play what was just loaded, and follow it. `moved`: another item is current
/// now, which is saved. One that repeats needs no writing each time.
async fn start(state: &AppState, moved: bool) -> Result<(), String> {
    let audio = state.engine.read().await.audio();
    tokio::task::spawn_blocking(move || audio.play())
        .await
        .map_err(|e| e.to_string())??;
    ensure_watcher(state);
    if moved {
        remember(state).await;
    } else {
        state.events.nudge();
    }
    Ok(())
}

/// Add several items at once, at the end or at `position`. The answer has
/// them in the order they play.
pub async fn add_all(
    state: &AppState,
    items: Vec<QueueItem>,
    position: Option<usize>,
) -> Result<Vec<QueueItem>, String> {
    catch_up(state).await;
    let items = state.queue.add_all(items, position)?;
    remember(state).await;
    Ok(items)
}

/// Change what is given of shuffle and repeat.
pub async fn set_mode(state: &AppState, shuffle: Option<bool>, repeat: Option<Repeat>) {
    catch_up(state).await;
    state.queue.set_mode(shuffle, repeat);
    remember(state).await;
}

/// Play the item called `id`.
pub async fn play_item(state: &AppState, id: &str) -> Result<QueueItem, String> {
    let index = state
        .queue
        .index_of(id)
        .ok_or_else(|| format!("no queue item {id}"))?;
    play_index(state, index).await
}

/// Before the queue is changed or moved on by hand: be where the engine is.
/// Otherwise a song that has just begun would be taken for the next one.
async fn catch_up(state: &AppState) {
    let snap = state.engine.read().await.audio().snapshot();
    if state.queue.catch_up(&snap) == Found::Moved {
        remember(state).await;
    }
}

/// Save the queue and tell event clients.
async fn remember(state: &AppState) {
    state.queue.changed.notify_one();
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
        tokio::spawn(ahead::watch(state.clone()));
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
    let item = QueueItem::new(req.file, req.url, req.title)
        .map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
    catch_up(&state).await;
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
    catch_up(&state).await;
    state.queue.clear();
    remember(&state).await;
    Json(state.queue.view())
}

/// DELETE /api/v1/queue/{id}
pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<QueueView>, ApiError> {
    catch_up(&state).await;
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
    catch_up(&state).await;
    if !state.queue.move_item(&req.id, req.to) {
        return Err(error(
            StatusCode::NOT_FOUND,
            format!("no queue item {}", req.id),
        ));
    }
    remember(&state).await;
    Ok(Json(state.queue.view()))
}

#[derive(Deserialize)]
pub struct ModeRequest {
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
}

/// POST /api/v1/queue/mode - Shuffle and repeat; what is left out stays
pub async fn mode(State(state): State<AppState>, Json(req): Json<ModeRequest>) -> Json<QueueView> {
    set_mode(&state, req.shuffle, req.repeat).await;
    Json(state.queue.view())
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
    catch_up(&state).await;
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
    catch_up(&state).await;
    let index = state.queue.current().map_or(0, |c| c + 1);
    let len = state.queue.len();
    let starts_over = len > 0 && state.queue.mode().1 == Repeat::All;
    if index >= len && !starts_over {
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
    catch_up(&state).await;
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
        q.add_all(vec![item("m"), item("n")], Some(1)).unwrap();
        assert_eq!(ids(&q), ["c", "m", "n", "x"]);
        assert_eq!(q.view().current.as_deref(), Some("x"));
        assert!(!q.remove("nope"));
        assert!(!q.move_item("nope", 0));
    }

    fn filled(n: usize, current: Option<usize>) -> PlayQueue {
        let q = PlayQueue::default();
        q.add_all((0..n).map(|i| item(&i.to_string())).collect(), None)
            .unwrap();
        q.lock().current = current;
        q
    }

    fn coming(q: &PlayQueue, broken: &[&str]) -> Option<(String, bool)> {
        q.lock().broken = broken.iter().map(|id| id.to_string()).collect();
        let next = q.lock().coming()?;
        Some((next.item.id, next.round))
    }

    #[test]
    fn what_is_opened_ahead() {
        let q = filled(4, Some(1));
        let is = |id: &str, round| Some((id.to_string(), round));
        assert_eq!(coming(&q, &[]), is("2", false));
        assert_eq!(coming(&q, &["2"]), is("3", false));
        assert_eq!(coming(&q, &["2", "3"]), None);
        q.set_mode(None, Some(Repeat::One));
        assert_eq!(coming(&q, &["2"]), is("1", false));
        assert_eq!(coming(&q, &["1"]), None);
        q.set_mode(None, Some(Repeat::All));
        assert_eq!(coming(&q, &[]), is("2", false));
        assert_eq!(coming(&q, &["2", "3"]), is("0", true));
        assert_eq!(coming(&q, &["2", "3", "0"]), is("1", true));
        assert_eq!(coming(&q, &["2", "3", "0", "1"]), None);
        q.lock().current = None;
        assert_eq!(coming(&q, &[]), None);
    }

    #[test]
    fn a_shuffled_round_begins_with_the_item_that_was_opened() {
        let q = filled(5, Some(0));
        q.set_mode(Some(true), Some(Repeat::All));
        for load_seq in 1..50 {
            q.lock().current = Some(4);
            let last = q.view().current.unwrap();
            let (first, round) = coming(&q, &[]).unwrap();
            assert!(round && first != last);
            // It stays that one, unless it is gone or can't be opened.
            assert_eq!(coming(&q, &[]).unwrap().0, first);
            let other = coming(&q, &[&first]).unwrap().0;
            assert!(other != first && other != last);
            let next = q.lock().coming().unwrap();
            let began = Followed {
                id: other.clone(),
                load_seq,
                track_ends: 3,
            };
            q.lock().advance(next, &began);
            let view = q.view();
            assert_eq!((view.current_index, view.current), (Some(0), Some(other)));
            assert_eq!(q.lock().loaded, Some((load_seq, 3)));
            assert_eq!(sorted(ids(&q)), ["0", "1", "2", "3", "4"]);
        }
        // One item alone follows itself.
        let q = filled(1, Some(0));
        q.set_mode(Some(true), Some(Repeat::All));
        q.lock().current = Some(0);
        assert_eq!(coming(&q, &[]), Some(("0".into(), true)));
    }

    fn sorted(mut ids: Vec<String>) -> Vec<String> {
        ids.sort_by_key(|id| id.parse::<usize>().unwrap());
        ids
    }

    #[test]
    fn shuffle_mixes_what_is_to_come_and_gives_the_order_back() {
        let q = filled(50, Some(9));
        let before = ids(&q);
        q.set_mode(Some(true), None);
        let mixed = ids(&q);
        assert_eq!(mixed[..10], before[..10]);
        assert_ne!(mixed[10..], before[10..]);
        assert_eq!(sorted(mixed.clone()), before);
        assert!(q.view().shuffle);
        // On again changes nothing.
        q.set_mode(Some(true), Some(Repeat::One));
        assert_eq!(ids(&q), mixed);

        // Goes on from wherever it has got to.
        q.lock().current = Some(20);
        let current = q.view().current;
        q.set_mode(Some(false), None);
        assert_eq!(ids(&q), before);
        assert_eq!(q.view().current, current);
        assert_eq!(q.view().repeat, Repeat::One);
    }

    #[test]
    fn shuffle_mixes_all_of_a_queue_that_has_ended() {
        let q = filled(50, Some(49));
        let before = ids(&q);
        // The last item still plays.
        q.lock().loaded = Some((1, 0));
        q.set_mode(Some(true), None);
        assert_eq!(ids(&q), before);
        q.set_mode(Some(false), None);
        q.lock().loaded = None;
        q.set_mode(Some(true), None);
        assert_ne!(ids(&q), before);
        assert_eq!(q.view().current, None);
    }

    #[test]
    fn a_shuffled_queue_can_be_changed_and_still_finds_its_order() {
        let q = filled(20, Some(0));
        q.set_mode(Some(true), None);
        let many = (100..130).map(|i| item(&i.to_string())).collect();
        // After the current one, as "play all" adds a folder.
        let added = q.add_all(many, Some(1)).unwrap();
        let added: Vec<String> = added.into_iter().map(|i| i.id).collect();
        assert_ne!(added, sorted(added.clone()));
        assert_eq!(ids(&q)[1..31], added);
        q.add(item("200"), None).unwrap();
        assert_eq!(ids(&q).last().unwrap(), "200");
        q.add(item("300"), Some(0)).unwrap();
        assert!(q.remove("7"));
        assert!(q.move_item("8", 2));

        let of = |range: std::ops::Range<usize>| range.map(|i| i.to_string());
        let want: Vec<String> = ["300", "0"]
            .map(String::from)
            .into_iter()
            .chain(of(100..130))
            .chain(of(1..7))
            .chain(of(8..20))
            .chain(["200".to_string()])
            .collect();
        let unshuffled: Vec<String> = q.unshuffled().into_iter().map(|i| i.id).collect();
        assert_eq!(unshuffled, want);
        assert!(q.view().shuffle);
        q.set_mode(Some(false), None);
        assert_eq!(ids(&q), want);
        assert_eq!(q.view().current.as_deref(), Some("0"));
    }

    #[test]
    fn what_plays_after_the_end_of_an_item() {
        let q = filled(3, Some(1));
        let after = |repeat, at| {
            q.set_mode(None, Some(repeat));
            q.lock().current = Some(at);
            let next = q.lock().after_end();
            next
        };
        assert_eq!(after(Repeat::Off, 1), Some(2));
        assert_eq!(after(Repeat::Off, 2), None);
        assert_eq!(after(Repeat::All, 2), Some(3));
        assert_eq!(after(Repeat::One, 2), Some(2));
        assert!(!q.lock().start_over());
        q.set_mode(None, Some(Repeat::All));
        assert!(q.lock().start_over());
        assert_eq!(ids(&q), ["0", "1", "2"]);

        // Shuffled, each round has an order of its own, and never the same
        // item twice in a row.
        q.set_mode(Some(true), None);
        for _ in 0..50 {
            q.lock().current = Some(2);
            let last = q.view().current;
            assert!(q.lock().start_over());
            assert_ne!(Some(&ids(&q)[0]), last.as_ref());
            assert_eq!(q.view().current, last);
            assert_eq!(sorted(ids(&q)), ["0", "1", "2"]);
        }
        q.clear();
        assert!(!q.lock().start_over());
        assert_eq!(q.mode(), (true, Repeat::All));
    }

    #[test]
    fn replacing_a_shuffled_queue_begins_where_asked() {
        let q = filled(3, Some(1));
        q.set_mode(Some(true), None);
        let before = q.view();
        let new: Vec<QueueItem> = (10..40).map(|i| item(&i.to_string())).collect();
        let (at, old) = q.replace(new.clone(), Some("25"));
        assert_eq!((at, ids(&q)[0].as_str()), (0, "25"));
        q.put_back(old);
        assert_eq!(q.view(), before);

        q.set_mode(Some(false), None);
        let (at, _) = q.replace(new, Some("25"));
        assert_eq!((at, ids(&q)[0].as_str()), (15, "10"));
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

        // Mixed, and the order from before that.
        q.lock().current = Some(0);
        q.set_mode(Some(true), Some(Repeat::All));
        q.add(item("c"), Some(1)).unwrap();
        let text = toml::to_string(&q.config()).unwrap();
        r.restore(&toml::from_str(&text).unwrap());
        assert_eq!(r.view(), q.view());
        r.set_mode(Some(false), None);
        assert_eq!(ids(&r), ["a", "c", "b"]);
        // An edited file, with an order that doesn't fit the items.
        r.restore(&QueueConfig {
            items: vec![item("a"), item("b"), item("c")],
            shuffle: true,
            unshuffled: ["x", "b", "b"].map(String::from).into(),
            ..QueueConfig::default()
        });
        r.set_mode(Some(false), None);
        assert_eq!(ids(&r), ["b", "a", "c"]);

        // A current id that is no longer queued is dropped.
        r.restore(&QueueConfig {
            items: vec![item("a")],
            current: Some("gone".into()),
            ..QueueConfig::default()
        });
        assert_eq!(r.view().current, None);
    }
}
