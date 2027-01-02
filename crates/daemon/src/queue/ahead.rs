// SPDX-License-Identifier: Apache-2.0

//! One queue item after another: the watcher that opens the next item while
//! the current one still plays, and sees to it that the queue is where the
//! engine is.

use std::path::PathBuf;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use super::{play_from, remember, Found, QueueItem, Stuck};
use crate::audio_engine::{EngineSnapshot, Next, PlayState};
use crate::AppState;

/// How often the watcher looks at the engine.
const WATCH_INTERVAL: Duration = Duration::from_millis(100);
/// When the next item is opened, before the current one ends: time enough for
/// a slow server to answer and for a disc to wake up.
const OPEN_AHEAD: Duration = Duration::from_secs(20);

/// What the watcher knows about the item after the current one.
#[derive(Default)]
struct Ahead {
    /// The engine's `load_seq` of the current one.
    after: u64,
    /// The item being opened.
    opening: Option<(String, JoinHandle<Result<Next, String>>)>,
    /// The engine can't play this one without a pause.
    refused: Option<String>,
}

/// Move on when a queue item plays to its end.
pub(super) async fn watch(state: AppState) {
    let mut tick = tokio::time::interval(WATCH_INTERVAL);
    let mut ahead = Ahead::default();
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = state.queue.changed.notified() => {}
        }
        let snap = state.engine.read().await.audio().snapshot();
        match state.queue.catch_up(&snap) {
            Found::Nothing => {}
            Found::Moved => remember(&state).await,
            // That needs no writing each time.
            Found::Again => state.events.nudge(),
            Found::Unwanted => {
                let next = {
                    let mut q = state.queue.lock();
                    q.seen = snap.load_seq;
                    q.loaded.take().and_then(|_| q.after_end())
                };
                let audio = state.engine.read().await.audio();
                if audio.snapshot().load_seq == snap.load_seq {
                    audio.stop();
                    move_on(&state, next).await;
                }
                continue;
            }
        }
        let ended = {
            let mut q = state.queue.lock();
            match q.loaded {
                Some((seq, _)) if seq < snap.load_seq => {
                    // Something else was loaded.
                    q.loaded = None;
                    None
                }
                Some((_, ends)) if snap.track_ends > ends => {
                    q.loaded = None;
                    Some(q.after_end())
                }
                _ => None,
            }
        };
        match ended {
            Some(next) => move_on(&state, next).await,
            None => ahead.look(&state, &snap).await,
        }
    }
}

/// Load the item at `next` and play it: nothing plays now.
async fn move_on(state: &AppState, next: Option<usize>) {
    let Some(next) = next else {
        // The end of the queue: the last item stays current.
        state.events.nudge();
        return;
    };
    if let Err(Stuck { tried, error }) = play_from(state, next).await {
        tracing::warn!("queue: stopped: {error}");
        if let Some(at) = tried.and_then(|id| state.queue.index_of(&id)) {
            state.queue.lock().current = Some(at);
            remember(state).await;
        }
    }
}

impl Ahead {
    /// Have the engine hold the item that comes next, as the queue is now.
    async fn look(&mut self, state: &AppState, snap: &EngineSnapshot) {
        if self.after != snap.load_seq {
            *self = Self {
                after: snap.load_seq,
                ..Self::default()
            };
        }
        let coming = {
            let mut q = state.queue.lock();
            let ours = q.loaded.filter(|(seq, _)| *seq == snap.load_seq);
            ours.and_then(|_| q.coming())
        };
        let item = coming
            .map(|c| c.item)
            .filter(|item| is_time(item, snap) && snap.state != PlayState::Stopped);
        if let Some(held) = &snap.next {
            if item.as_ref().is_some_and(|i| i.id == *held) {
                return;
            }
            let _ = state.engine.read().await.audio().set_next(None);
        }
        let Some(item) = item else {
            self.opening = None;
            return;
        };
        if self.refused.as_ref() == Some(&item.id) {
            return;
        }
        match self.opening.take() {
            Some((id, work)) if id == item.id => {
                if !work.is_finished() {
                    self.opening = Some((id, work));
                    return;
                }
                let opened = work.await.map_err(|e| e.to_string()).and_then(|n| n);
                match opened {
                    Ok(next) => {
                        let audio = state.engine.read().await.audio();
                        if let Err(e) = audio.set_next(Some(next)) {
                            tracing::info!("queue: a pause before the next item: {e}");
                            self.refused = Some(id);
                        }
                    }
                    Err(e) => {
                        tracing::warn!("queue: cannot play an item: {e}");
                        state.queue.lock().broken.insert(id);
                    }
                }
            }
            _ => self.opening = Some((item.id.clone(), open(state, item))),
        }
    }
}

/// Whether `item` should be open by now. A file also is when nobody knows how
/// long the current item lasts, or when a tenth of it is left, because some
/// files only give an estimate. A server would not wait for that long.
fn is_time(item: &QueueItem, snap: &EngineSnapshot) -> bool {
    let Some(left) = snap.remaining else {
        // Or it follows already.
        return item.url.is_none() || snap.next.as_ref() == Some(&item.id);
    };
    let tenth = snap.media.as_ref().and_then(|m| {
        let frames = m.total_frames? as f64;
        Some(Duration::from_secs_f64(
            frames / f64::from(m.sample_rate.max(1)) / 10.0,
        ))
    });
    left <= OPEN_AHEAD || item.url.is_none() && tenth.is_some_and(|t| left <= t)
}

/// Open `item` for the engine, off the async runtime.
fn open(state: &AppState, item: QueueItem) -> JoinHandle<Result<Next, String>> {
    let library = state.library.clone();
    let rt = Handle::current();
    tokio::task::spawn_blocking(move || {
        if let Some(url) = &item.url {
            let buffer = audio_ninja::netstream::DEFAULT_BUFFER_MS;
            let stream = crate::netstream::open_url(url, buffer, rt)?;
            return Ok(Next::stream(item.id, stream));
        }
        let path = match item.library {
            // Checked again, as when it is loaded.
            Some(path) => library.track(&path).map_err(|e| e.to_string())?,
            None => PathBuf::from(item.file.unwrap_or_default()),
        };
        Next::open(item.id, path)
    })
}
