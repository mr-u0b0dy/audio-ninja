// SPDX-License-Identifier: Apache-2.0

//! The uploads folder: files sent from a phone or browser.
//!
//! The daemon owns this folder and deletes from it (old files, and the
//! oldest when it is full), so it only uses one it made: a marker file says
//! so, and a folder with other files and no marker is refused.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tracing::{info, warn};

use super::paths::{is_audio_name, is_plain_name, stem};

const MARKER: &str = ".audio-ninja-uploads";
const MARKER_TEXT: &str = "Audio Ninja keeps uploaded files in this folder and deletes old ones.\n";
/// Part of the name of a file that is still arriving.
const PARTIAL: &str = ".part.";
const MB: u64 = 1024 * 1024;

/// How uploads are kept (`[library.uploads]` in the setup file).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UploadSettings {
    pub enabled: bool,
    /// Where they go, if not the usual place. Only the setup file sets it:
    /// the daemon deletes files there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// Largest file accepted.
    pub max_file_mb: u32,
    /// Largest size of all uploads together; the oldest go to make room.
    pub max_total_mb: u32,
    /// Uploads older than this are deleted; 0 keeps them.
    pub keep_days: u32,
}

impl Default for UploadSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            dir: None,
            max_file_mb: 500,
            max_total_mb: 5_000,
            keep_days: 30,
        }
    }
}

impl UploadSettings {
    pub fn max_file(&self) -> u64 {
        u64::from(self.max_file_mb) * MB
    }

    fn max_total(&self) -> u64 {
        u64::from(self.max_total_mb) * MB
    }

    pub fn check(&self) -> Result<(), String> {
        if self.max_file_mb == 0 {
            return Err("max_file_mb must be at least 1".into());
        }
        if self.max_total_mb < self.max_file_mb {
            return Err("max_total_mb must be at least max_file_mb".into());
        }
        Ok(())
    }
}

/// Why an upload was refused.
#[derive(Debug, thiserror::Error)]
pub enum UploadError {
    #[error("the file is larger than the {0} MB allowed")]
    TooLarge(u32),
    #[error("this is not an audio file that can be played")]
    NotAudio,
    #[error("the uploads folder is full: everything in it is in the queue or playing")]
    Full,
    /// The sender stopped before the end.
    #[error("the upload stopped before the end")]
    Stopped,
    #[error("could not store the file: {0}")]
    Io(#[from] io::Error),
}

/// Whether `dir` is the daemon's, or can become so: it is not there yet, or
/// is empty.
pub fn check(dir: &Path) -> io::Result<()> {
    if dir.join(MARKER).is_file() || !dir.exists() || std::fs::read_dir(dir)?.next().is_none() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{} holds other files; uploads need a folder of their own",
        dir.display()
    )))
}

/// Make the uploads folder, or check that it is one.
fn prepare(dir: &Path) -> io::Result<()> {
    check(dir)?;
    let marker = dir.join(MARKER);
    if marker.is_file() {
        return Ok(());
    }
    if !dir.exists() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
    }
    std::fs::write(marker, MARKER_TEXT)
}

/// One message to the thread that stores an upload.
pub enum Chunk {
    Data(Bytes),
    /// All of it has arrived.
    End,
}

/// A file that is still arriving; deleted unless it is [kept](Self::keep).
struct Partial {
    path: PathBuf,
    file: Option<File>,
}

impl Partial {
    fn create(dir: &Path, ext: &str) -> io::Result<Self> {
        let path = dir.join(format!(".{}{PARTIAL}{ext}", uuid::Uuid::new_v4().simple()));
        let file = File::options().write(true).create_new(true).open(&path)?;
        Ok(Self {
            path,
            file: Some(file),
        })
    }

    /// Give the file its name in the folder: `name`, or `name (2)`, ….
    fn keep(mut self, dir: &Path, name: &str) -> io::Result<PathBuf> {
        let (base, ext) = name.rsplit_once('.').unwrap_or((name, ""));
        let target = std::iter::once(name.to_string())
            .chain((2..).map(|n| format!("{base} ({n}).{ext}")))
            .map(|n| dir.join(n))
            .find(|p| !p.exists())
            .expect("an endless supply of numbers");
        std::fs::rename(&self.path, &target)?;
        self.path = PathBuf::new();
        Ok(target)
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        // Closed first: Windows does not delete an open file.
        self.file = None;
        if !self.path.as_os_str().is_empty() {
            if let Err(e) = std::fs::remove_file(&self.path) {
                warn!("could not delete {}: {e}", self.path.display());
            }
        }
    }
}

/// Store an upload as it arrives. Blocks until `End`, an error, or the
/// sender going away. `in_use` says which files must stay when making room.
pub fn receive(
    dir: &Path,
    name: &str,
    settings: &UploadSettings,
    mut chunks: mpsc::Receiver<Chunk>,
    gate: &std::sync::Mutex<()>,
    in_use: impl Fn(&Path) -> bool,
) -> Result<PathBuf, UploadError> {
    prepare(dir)?;
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    let mut partial = Partial::create(dir, ext)?;
    let mut size = 0u64;
    loop {
        match chunks.blocking_recv() {
            Some(Chunk::Data(data)) => {
                size += data.len() as u64;
                if size > settings.max_file() {
                    return Err(UploadError::TooLarge(settings.max_file_mb));
                }
                if let Some(file) = partial.file.as_mut() {
                    file.write_all(&data)?;
                }
            }
            Some(Chunk::End) => break,
            None => return Err(UploadError::Stopped),
        }
    }
    partial.file = None;
    if super::index::read_file(&partial.path).is_none() {
        return Err(UploadError::NotAudio);
    }
    // One at a time, so that names and the room made are right.
    let _gate = gate.lock().unwrap_or_else(|p| p.into_inner());
    if !clean_up(dir, settings, size, &in_use)? {
        return Err(UploadError::Full);
    }
    Ok(partial.keep(dir, name)?)
}

struct Stored {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
}

fn stored(dir: &Path) -> io::Result<Vec<Stored>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(meta) = entry.metadata() else { continue };
        // Regular files only: a link here is not ours.
        if is_plain_name(name) && is_audio_name(name) && meta.is_file() {
            files.push(Stored {
                path: entry.path(),
                len: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    files.sort_by_key(|f| f.modified);
    Ok(files)
}

/// How many uploads there are, and their size together.
pub fn usage(dir: &Path) -> (usize, u64) {
    let files = stored(dir).unwrap_or_default();
    (files.len(), files.iter().map(|f| f.len).sum())
}

/// Delete uploads past their age, then the oldest until `incoming` more
/// bytes fit. Files `in_use` stay. Returns whether they fit now.
pub fn clean_up(
    dir: &Path,
    settings: &UploadSettings,
    incoming: u64,
    in_use: &impl Fn(&Path) -> bool,
) -> io::Result<bool> {
    // Never in a folder that is not the daemon's.
    if !dir.join(MARKER).is_file() {
        return Ok(true);
    }
    let max_age = (settings.keep_days > 0)
        .then(|| Duration::from_secs(u64::from(settings.keep_days) * 24 * 3600));
    let now = SystemTime::now();
    let files = stored(dir)?;
    let mut total: u64 = files.iter().map(|f| f.len).sum();
    for file in files {
        let old =
            max_age.is_some_and(|max| now.duration_since(file.modified).is_ok_and(|age| age > max));
        let full = total.saturating_add(incoming) > settings.max_total();
        if !(old || full) || in_use(&file.path) {
            continue;
        }
        match std::fs::remove_file(&file.path) {
            Ok(()) => {
                total -= file.len;
                let why = if old { "its age" } else { "room" };
                info!("deleted the upload {} for {why}", file.path.display());
            }
            Err(e) => warn!("could not delete {}: {e}", file.path.display()),
        }
    }
    Ok(total.saturating_add(incoming) <= settings.max_total())
}

/// Delete what uploads left behind when the daemon stopped. Only at start:
/// later, such a file is still arriving.
pub fn delete_partials(dir: &Path) {
    if !dir.join(MARKER).is_file() {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let partial = name.to_str().is_some_and(|n| {
            n.starts_with('.') && stem(n).ends_with(PARTIAL.trim_end_matches('.'))
        });
        if partial {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(dir: &Path, name: &str, len: u64, days_old: u64) -> PathBuf {
        let path = dir.join(name);
        let f = File::create(&path).unwrap();
        f.set_len(len).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(days_old * 24 * 3600))
            .unwrap();
        path
    }

    fn settings(max_total_mb: u32, keep_days: u32) -> UploadSettings {
        UploadSettings {
            max_file_mb: 1,
            max_total_mb,
            keep_days,
            ..Default::default()
        }
    }

    #[test]
    fn old_uploads_go_and_files_in_use_stay() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("uploads");
        prepare(&dir).unwrap();
        let old = put(&dir, "old.mp3", 10, 40);
        let queued = put(&dir, "queued.mp3", 10, 40);
        let new = put(&dir, "new.mp3", 10, 1);
        let other = put(&dir, "notes.txt", 10, 40);
        let q = queued.clone();
        assert!(clean_up(&dir, &settings(5, 0), 0, &|_| false).unwrap());
        assert!(old.exists(), "0 days keeps everything");
        assert!(clean_up(&dir, &settings(5, 30), 0, &move |p| p == q).unwrap());
        assert!(!old.exists());
        assert!(queued.exists() && new.exists() && other.exists());
    }

    #[test]
    fn the_oldest_make_room() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("uploads");
        prepare(&dir).unwrap();
        let a = put(&dir, "a.mp3", MB, 3);
        let b = put(&dir, "b.mp3", MB, 2);
        let c = put(&dir, "c.mp3", MB, 1);
        assert!(clean_up(&dir, &settings(3, 30), MB, &|_| false).unwrap());
        assert!(!a.exists() && b.exists() && c.exists());
        // Nothing may go: it does not fit, and nothing is lost.
        assert!(!clean_up(&dir, &settings(2, 30), MB, &|_| true).unwrap());
        assert!(b.exists() && c.exists());
        assert_eq!(usage(&dir), (2, 2 * MB));
    }

    #[test]
    fn a_folder_with_other_files_is_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let music = tmp.path().join("music");
        std::fs::create_dir(&music).unwrap();
        let song = put(&music, "song.mp3", MB, 400);
        let part = put(&music, ".x.part.mp3", 1, 0);
        assert!(prepare(&music).is_err());
        assert!(clean_up(&music, &settings(1, 1), MB, &|_| false).unwrap());
        delete_partials(&music);
        assert!(song.exists() && part.exists());

        let own = tmp.path().join("own/uploads");
        prepare(&own).unwrap();
        prepare(&own).unwrap();
        let part = put(&own, ".x.part.mp3", 1, 0);
        delete_partials(&own);
        assert!(!part.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&own).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
    }

    #[test]
    fn settings_are_checked() {
        assert!(UploadSettings::default().check().is_ok());
        assert!(settings(0, 1).check().is_err());
        assert!(UploadSettings {
            max_file_mb: 0,
            ..Default::default()
        }
        .check()
        .is_err());
    }
}
