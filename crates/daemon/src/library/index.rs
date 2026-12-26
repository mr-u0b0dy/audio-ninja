// SPDX-License-Identifier: Apache-2.0

//! What the library's files hold: tags, length and channels.
//!
//! Kept in memory, keyed by a file's real path, and valid while its size and
//! modification time stay the same. A background thread fills it; a listing
//! reads what that has not reached yet.

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use audio_ninja::tags::AudioFile;
use tracing::{debug, info, warn};

use super::paths::{is_audio_name, is_plain_name};

/// Files kept in the index.
const MAX_FILES: usize = 200_000;
/// Folders inside folders followed by the scan and when queueing.
pub const MAX_DEPTH: usize = 32;
/// Rest between files, so a scan leaves the disk to playback.
const SCAN_REST: Duration = Duration::from_millis(1);

struct Entry {
    len: u64,
    modified: Option<SystemTime>,
    /// `None` when the file does not open as audio.
    audio: Option<Arc<AudioFile>>,
}

/// What the index knows about a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Known {
    /// Not read yet, or changed since.
    Unread,
    /// It does not open as audio.
    Unreadable,
    Audio(Arc<AudioFile>),
}

#[derive(Default)]
pub struct Index {
    entries: Mutex<HashMap<PathBuf, Entry>>,
    /// Counts scans asked for and finished: a scan runs while they differ,
    /// and stops when a newer one is asked for.
    asked: AtomicU64,
    finished: AtomicU64,
}

/// Read a file's tags. Decoders see whatever is in the file, so a panic in
/// one counts as "not audio" instead of ending the thread.
pub fn read_file(path: &Path) -> Option<AudioFile> {
    match std::panic::catch_unwind(|| audio_ninja::tags::read(path)) {
        Ok(Ok(audio)) => Some(audio),
        Ok(Err(e)) => {
            debug!("{}: {e}", path.display());
            None
        }
        Err(_) => {
            warn!("{}: the decoder failed on this file", path.display());
            None
        }
    }
}

impl Index {
    fn entries(&self) -> MutexGuard<'_, HashMap<PathBuf, Entry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What is known about the file at `path` (a real path).
    pub fn get(&self, path: &Path, meta: &Metadata) -> Known {
        match self.entries().get(path) {
            Some(e) if e.len == meta.len() && e.modified == meta.modified().ok() => {
                match &e.audio {
                    Some(a) => Known::Audio(a.clone()),
                    None => Known::Unreadable,
                }
            }
            _ => Known::Unread,
        }
    }

    /// Like [`Self::get`], reading the file if it has not been. Blocks.
    pub fn read(&self, path: &Path, meta: &Metadata) -> Known {
        let known = self.get(path, meta);
        if known != Known::Unread {
            return known;
        }
        let audio = read_file(path).map(Arc::new);
        let known = audio.clone().map_or(Known::Unreadable, Known::Audio);
        let mut entries = self.entries();
        if entries.len() < MAX_FILES || entries.contains_key(path) {
            entries.insert(
                path.to_path_buf(),
                Entry {
                    len: meta.len(),
                    modified: meta.modified().ok(),
                    audio,
                },
            );
        }
        known
    }

    pub fn forget(&self, path: &Path) {
        self.entries().remove(path);
    }

    /// How many audio files are known, and whether a scan is running.
    pub fn status(&self) -> (usize, bool) {
        let tracks = self
            .entries()
            .values()
            .filter(|e| e.audio.is_some())
            .count();
        let scanning = self.asked.load(Ordering::Acquire) != self.finished.load(Ordering::Acquire);
        (tracks, scanning)
    }

    /// Read every track in `roots` on a background thread, and forget files
    /// that are gone. A scan that is running stops.
    pub fn scan(self: &Arc<Self>, roots: Vec<PathBuf>) {
        let id = self.asked.fetch_add(1, Ordering::AcqRel) + 1;
        let index = self.clone();
        let spawned = std::thread::Builder::new()
            .name("library-scan".into())
            .spawn(move || index.run_scan(id, &roots));
        if let Err(e) = spawned {
            warn!("could not start the library scan: {e}");
            self.finished.fetch_max(id, Ordering::AcqRel);
        }
    }

    fn run_scan(&self, id: u64, roots: &[PathBuf]) {
        let current = || self.asked.load(Ordering::Acquire) == id;
        let mut seen = HashSet::new();
        for root in roots {
            let Ok(root) = root.canonicalize() else {
                continue;
            };
            walk(&root, &mut |file, meta| {
                if seen.len() >= MAX_FILES || !current() {
                    return false;
                }
                if self.get(file, meta) == Known::Unread {
                    self.read(file, meta);
                    std::thread::sleep(SCAN_REST);
                }
                seen.insert(file.to_path_buf());
                true
            });
        }
        if current() {
            self.entries().retain(|path, _| seen.contains(path));
            info!("library scan: {} files", seen.len());
        }
        self.finished.fetch_max(id, Ordering::AcqRel);
    }
}

/// One entry of a folder, links followed.
pub struct Item {
    pub name: String,
    pub real: PathBuf,
    pub meta: Metadata,
}

/// What a folder shows: its sub folders and audio files, in order. Hidden
/// and unreadable entries, names that are not valid text, and links that
/// lead out of `root` are left out. `dir` and `root` are real paths.
pub fn list(root: &Path, dir: &Path) -> std::io::Result<(Vec<Item>, Vec<Item>)> {
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(dir)?.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !is_plain_name(&name) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // Only a link can lead elsewhere (a junction counts as one).
        let real = if kind.is_symlink() {
            match entry.path().canonicalize() {
                Ok(real) if real.starts_with(root) => real,
                _ => continue,
            }
        } else {
            entry.path()
        };
        let Ok(meta) = std::fs::metadata(&real) else {
            continue;
        };
        let item = Item { name, real, meta };
        if item.meta.is_dir() {
            folders.push(item);
        } else if item.meta.is_file() && is_audio_name(&item.name) {
            files.push(item);
        }
    }
    for items in [&mut folders, &mut files] {
        items.sort_by(|a, b| super::paths::natural_cmp(&a.name, &b.name));
    }
    Ok((folders, files))
}

/// Call `each` for every audio file under `root` (a real path) until it
/// returns false. A folder reached twice through links is walked once.
fn walk(root: &Path, each: &mut dyn FnMut(&Path, &Metadata) -> bool) {
    let mut done = HashSet::new();
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        if !done.insert(dir.clone()) {
            continue;
        }
        let Ok((folders, files)) = list(root, &dir) else {
            continue;
        };
        for f in &files {
            if !each(&f.real, &f.meta) {
                return;
            }
        }
        if depth < MAX_DEPTH {
            todo.extend(folders.into_iter().rev().map(|f| (f.real, depth + 1)));
        }
    }
}
