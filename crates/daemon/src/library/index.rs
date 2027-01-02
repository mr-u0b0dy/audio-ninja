// SPDX-License-Identifier: Apache-2.0

//! What the library's files hold: tags, length and channels.
//!
//! Kept in memory, keyed by a file's real path, and valid while its size and
//! modification time stay the same. A background thread fills it; a listing
//! reads what that has not reached yet. Search, artists and albums are made
//! from it (`catalogue.rs`).
//!
//! It is saved in a file (`saved.rs`), so that a large library is read once
//! and not at every start. After that a scan only looks at which files are
//! there and when they changed.

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use audio_ninja::tags::AudioFile;
use tracing::{debug, info, warn};

use super::catalogue::{Catalogue, Found};
use super::paths::{is_audio_name, is_plain_name};
use super::saved;

/// Files kept in the index.
const MAX_FILES: usize = 200_000;
/// Folders inside folders followed by the scan and when queueing.
pub const MAX_DEPTH: usize = 32;
/// Rest between files, so a scan leaves the disk to playback.
const SCAN_REST: Duration = Duration::from_millis(1);
/// How often a long scan saves what it has.
const SAVE_EVERY: Duration = Duration::from_secs(120);
/// How old the last look at the files may be when someone searches…
const STALE: Duration = Duration::from_secs(5 * 60);
/// …unless looking takes long, as on a slow drive: then this many times that.
const STALE_TIMES: u32 = 20;

/// A file in the index.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its library path.
    pub path: Arc<str>,
    pub len: u64,
    pub modified: Option<SystemTime>,
    /// `None` when the file does not open as audio.
    pub audio: Option<Arc<AudioFile>>,
    /// The scan that last saw it.
    seen: u64,
}

impl Entry {
    pub fn new(
        path: Arc<str>,
        len: u64,
        modified: Option<SystemTime>,
        audio: Option<Arc<AudioFile>>,
    ) -> Self {
        Self {
            path,
            len,
            modified,
            audio,
            seen: 0,
        }
    }

    /// The id of the library folder it is in.
    pub fn folder(&self) -> &str {
        self.path.split('/').next().unwrap_or_default()
    }

    fn known(&self) -> Known {
        self.audio.clone().map_or(Known::Unreadable, Known::Audio)
    }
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

/// A library folder to scan.
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub id: String,
    /// Its real path; `None` when it can't be used now, like a drive that is
    /// not plugged in. What is known about its files is kept for later.
    pub dir: Option<PathBuf>,
}

/// The catalogue, and which state of the index it is made from.
struct Made {
    catalogue: Arc<Catalogue>,
    revision: u64,
    at: Instant,
    took: Duration,
}

/// The last scan that came to its end.
struct LastScan {
    at: Instant,
    took: Duration,
}

#[derive(Default)]
pub struct Index {
    entries: Mutex<HashMap<PathBuf, Entry>>,
    /// The folders that can't be used now. What is in them is not found.
    away: Mutex<HashSet<String>>,
    /// Goes up when what can be found changes.
    revision: AtomicU64,
    /// Counts scans asked for and finished: a scan runs while they differ,
    /// and stops when a newer one is asked for.
    asked: AtomicU64,
    finished: AtomicU64,
    last: Mutex<Option<LastScan>>,
    made: Mutex<Option<Made>>,
    /// Where it is saved, if it is.
    file: Option<PathBuf>,
    /// Held while that file is read or written; whether it has been read.
    loaded: Mutex<bool>,
    /// Something in it is not saved yet.
    dirty: AtomicBool,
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Index {
    pub fn saved_in(file: Option<PathBuf>) -> Self {
        Self {
            file,
            ..Self::default()
        }
    }

    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.dirty.store(true, Ordering::Release);
    }

    /// What is known about the file at `path` (a real path).
    pub fn get(&self, path: &Path, meta: &Metadata) -> Known {
        match lock(&self.entries).get(path) {
            Some(e) if e.len == meta.len() && e.modified == meta.modified().ok() => e.known(),
            _ => Known::Unread,
        }
    }

    /// Like [`Self::get`], reading the file if it has not been. `library` is
    /// its library path. Blocks.
    pub fn read(&self, path: &Path, meta: &Metadata, library: &str) -> Known {
        let known = self.get(path, meta);
        if known != Known::Unread {
            return known;
        }
        let audio = read_file(path).map(Arc::new);
        let mut entry = Entry::new(library.into(), meta.len(), meta.modified().ok(), audio);
        // A scan that is running may have passed its folder before it came.
        entry.seen = self.asked.load(Ordering::Acquire);
        let known = entry.known();
        let mut entries = lock(&self.entries);
        if entries.len() < MAX_FILES || entries.contains_key(path) {
            entries.insert(path.to_path_buf(), entry);
            drop(entries);
            self.changed();
        }
        known
    }

    pub fn forget(&self, path: &Path) {
        if lock(&self.entries).remove(path).is_some() {
            self.changed();
        }
    }

    /// Forget the files of the folder `id` that are gone. Blocks.
    pub fn forget_deleted(&self, id: &str) {
        let files: Vec<PathBuf> = lock(&self.entries)
            .iter()
            .filter(|(_, e)| e.folder() == id)
            .map(|(path, _)| path.clone())
            .collect();
        for path in files.iter().filter(|p| !p.exists()) {
            self.forget(path);
        }
    }

    /// How many audio files are known, and whether a scan is running.
    pub fn status(&self) -> (usize, bool) {
        let away = lock(&self.away).clone();
        let tracks = lock(&self.entries)
            .values()
            .filter(|e| e.audio.is_some() && !away.contains(e.folder()))
            .count();
        (tracks, self.scanning())
    }

    fn scanning(&self) -> bool {
        self.asked.load(Ordering::Acquire) != self.finished.load(Ordering::Acquire)
    }

    /// Say which folders can be used now, before looking something up. Starts
    /// a scan when one has come back, or when the last look at the files is
    /// old. So files that were added are found without a folder being opened,
    /// and drives can sleep while nobody searches.
    pub fn refresh(self: &Arc<Self>, roots: Vec<Root>) {
        let came_back = self.set_away(&roots);
        let due = match &*lock(&self.last) {
            Some(last) => last.at.elapsed() > STALE.max(last.took * STALE_TIMES),
            None => true,
        };
        if came_back || (due && !self.scanning()) {
            self.scan(roots);
        }
    }

    /// Returns whether a folder can be used again that could not.
    fn set_away(&self, roots: &[Root]) -> bool {
        let now: HashSet<String> = roots
            .iter()
            .filter(|r| r.dir.is_none())
            .map(|r| r.id.clone())
            .collect();
        let mut away = lock(&self.away);
        if *away == now {
            return false;
        }
        let came_back = away
            .iter()
            .any(|id| roots.iter().any(|r| r.id == *id && r.dir.is_some()));
        *away = now;
        drop(away);
        self.make_anew();
        came_back
    }

    /// Whole folders have come or gone: an old catalogue won't do, not even
    /// for a moment.
    fn make_anew(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        *lock(&self.made) = None;
    }

    /// Everything that can be found, as songs, artists and albums. While a
    /// scan runs it can be a moment old: making it takes a while when there
    /// are many files. Blocks.
    pub fn catalogue(&self) -> Arc<Catalogue> {
        let scanning = self.scanning();
        let mut made = lock(&self.made);
        let revision = self.revision.load(Ordering::Acquire);
        if let Some(m) = &*made {
            let recent = m.at.elapsed() < Duration::from_secs(1).max(m.took * 10);
            if m.revision == revision || (scanning && recent) {
                return m.catalogue.clone();
            }
        }
        let start = Instant::now();
        let away = lock(&self.away).clone();
        let found = lock(&self.entries)
            .values()
            .filter(|e| !away.contains(e.folder()))
            .filter_map(|e| {
                Some(Found {
                    path: e.path.clone(),
                    len: e.len,
                    audio: e.audio.clone()?,
                })
            })
            .collect();
        let catalogue = Arc::new(Catalogue::new(found));
        *made = Some(Made {
            catalogue: catalogue.clone(),
            revision,
            at: Instant::now(),
            took: start.elapsed(),
        });
        catalogue
    }

    /// Read every new and changed track in `roots` on a background thread,
    /// and forget files that are gone. A scan that is running stops.
    pub fn scan(self: &Arc<Self>, roots: Vec<Root>) {
        let id = self.asked.fetch_add(1, Ordering::AcqRel) + 1;
        self.set_away(&roots);
        // At once: a folder that was taken out is not searched any more.
        let dropped = {
            let mut entries = lock(&self.entries);
            let before = entries.len();
            entries.retain(|_, e| roots.iter().any(|r| r.id == e.folder()));
            before - entries.len()
        };
        if dropped > 0 {
            self.changed();
            self.make_anew();
        }
        let index = self.clone();
        let spawned = std::thread::Builder::new()
            .name("library-scan".into())
            .spawn(move || index.run_scan(id, &roots));
        if let Err(e) = spawned {
            warn!("could not start the library scan: {e}");
            self.finished.fetch_max(id, Ordering::AcqRel);
        }
    }

    fn run_scan(&self, id: u64, roots: &[Root]) {
        let start = Instant::now();
        let current = || self.asked.load(Ordering::Acquire) == id;
        self.load(roots);
        let mut saved = Instant::now();
        let mut files = 0;
        let mut unreadable = Vec::new();
        for root in roots {
            let Some(dir) = &root.dir else { continue };
            let Ok(dir) = dir.canonicalize() else {
                unreadable.push(dir.clone());
                continue;
            };
            let missed = walk(&dir, &root.id, &mut |file, meta, library| {
                if files >= MAX_FILES || !current() {
                    return false;
                }
                if self.get(file, meta) == Known::Unread {
                    self.read(file, meta, library);
                    std::thread::sleep(SCAN_REST);
                }
                self.see(file, library, id);
                files += 1;
                if saved.elapsed() > SAVE_EVERY {
                    self.save(roots);
                    saved = Instant::now();
                }
                true
            });
            unreadable.extend(missed);
        }
        if current() {
            let away = lock(&self.away).clone();
            let mut entries = lock(&self.entries);
            let before = entries.len();
            // What could not be looked at may be there still: a network drive
            // can fail for a moment.
            entries.retain(|path, e| {
                e.seen >= id
                    || away.contains(e.folder())
                    || unreadable.iter().any(|dir| path.starts_with(dir))
            });
            let gone = before - entries.len();
            drop(entries);
            if gone > 0 {
                self.changed();
            }
            self.save(roots);
            let took = start.elapsed();
            *lock(&self.last) = Some(LastScan {
                at: Instant::now(),
                took,
            });
            info!("library scan: {files} files in {:.1} s", took.as_secs_f64());
        }
        self.finished.fetch_max(id, Ordering::AcqRel);
    }

    /// Note that scan `id` saw the file at `path`, which is called `library`.
    fn see(&self, path: &Path, library: &str, id: u64) {
        if let Some(e) = lock(&self.entries).get_mut(path) {
            // The first of several links to a file gives it its name.
            if e.seen < id && *e.path != *library {
                e.path = library.into();
                self.changed();
            }
            e.seen = id;
        }
    }

    /// Take over what an earlier run saved, the first time.
    fn load(&self, roots: &[Root]) {
        let Some(file) = &self.file else { return };
        let mut loaded = lock(&self.loaded);
        if std::mem::replace(&mut *loaded, true) {
            return;
        }
        match saved::read(file, roots, MAX_FILES) {
            Ok(old) if old.is_empty() => {}
            Ok(old) => {
                let mut entries = lock(&self.entries);
                for (path, entry) in old {
                    entries.entry(path).or_insert(entry);
                }
                drop(entries);
                self.revision.fetch_add(1, Ordering::AcqRel);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => warn!("{}: {e}; reading the library again", file.display()),
        }
    }

    /// Save it if something has changed.
    fn save(&self, roots: &[Root]) {
        let Some(file) = &self.file else { return };
        let _gate = lock(&self.loaded);
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let entries: Vec<(PathBuf, Entry)> = lock(&self.entries)
            .iter()
            .map(|(path, e)| (path.clone(), e.clone()))
            .collect();
        if let Err(e) = saved::write(file, roots, &entries) {
            self.dirty.store(true, Ordering::Release);
            warn!("could not save what is in the library: {e}");
        }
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

/// Call `each` for every audio file under `root` (a real path), whose library
/// path is `id`, until it returns false. A folder reached twice through links
/// is walked once. Returns the folders that could not be read.
fn walk(
    root: &Path,
    id: &str,
    each: &mut dyn FnMut(&Path, &Metadata, &str) -> bool,
) -> Vec<PathBuf> {
    let mut missed = Vec::new();
    let mut done = HashSet::new();
    let mut todo = vec![(root.to_path_buf(), id.to_string(), 0)];
    while let Some((dir, library, depth)) = todo.pop() {
        if !done.insert(dir.clone()) {
            continue;
        }
        let Ok((folders, files)) = list(root, &dir) else {
            missed.push(dir);
            continue;
        };
        for f in &files {
            if !each(&f.real, &f.meta, &format!("{library}/{}", f.name)) {
                return missed;
            }
        }
        if depth < MAX_DEPTH {
            todo.extend(folders.into_iter().rev().map(|f| {
                let library = format!("{library}/{}", f.name);
                (f.real, library, depth + 1)
            }));
        }
    }
    missed
}
