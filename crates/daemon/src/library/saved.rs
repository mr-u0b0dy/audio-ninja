// SPDX-License-Identifier: Apache-2.0

//! The index in a file, so that the tags of a large library, or of one on a
//! slow drive, are not read again at every start.
//!
//! One JSON value to a line: first the folders, then the files. Nothing is
//! lost with it: whatever does not fit is read from the music again.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, BufWriter, Error, ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use audio_ninja::tags::AudioFile;
use serde::{Deserialize, Serialize};

use super::index::{Entry, Root};

/// Goes up when more is read from a file than before: then all are read again.
const FORMAT: u32 = 1;
/// Another version may open what this one could not.
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Deserialize)]
struct Head {
    audio_ninja_library: u32,
    version: String,
    /// Where each folder was, by its id.
    folders: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
struct Line<'a> {
    /// The library path.
    path: std::borrow::Cow<'a, str>,
    /// Where the file is, when the library path doesn't say: behind a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    real: Option<String>,
    len: u64,
    /// Seconds and nanoseconds after 1970.
    modified: Option<(u64, u32)>,
    audio: Option<AudioFile>,
}

/// The real path that a library path stands for if no link is on the way.
fn plain_path(dir: &Path, library: &str) -> PathBuf {
    let mut path = dir.to_path_buf();
    path.extend(library.split('/').skip(1));
    path
}

/// What `file` has about the folders in `roots`, as far as they are where
/// they were. A folder that can't be used now has to wait for the next scan.
pub fn read(file: &Path, roots: &[Root], most: usize) -> Result<Vec<(PathBuf, Entry)>> {
    let bad = |e: serde_json::Error| Error::new(ErrorKind::InvalidData, e);
    let mut lines = BufReader::new(std::fs::File::open(file)?).lines();
    let head: Head = match lines.next() {
        Some(line) => serde_json::from_str(&line?).map_err(bad)?,
        None => return Ok(Vec::new()),
    };
    if head.audio_ninja_library != FORMAT {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for line in lines.take(most) {
        let line = line?;
        // The end of it can be missing after a crash.
        let Ok(line) = serde_json::from_str::<Line<'_>>(&line) else {
            break;
        };
        let id = line.path.split('/').next().unwrap_or_default();
        let Some(was) = head.folders.get(id) else {
            continue;
        };
        let dir = Path::new(was);
        let Some(root) = roots.iter().find(|r| r.id == id) else {
            continue;
        };
        if root.dir.as_deref().is_some_and(|now| now != dir) {
            continue;
        }
        if line.audio.is_none() && head.version != VERSION {
            continue;
        }
        let real = match line.real {
            Some(real) => PathBuf::from(real),
            None => plain_path(dir, &line.path),
        };
        let modified = line
            .modified
            .and_then(|(s, n)| SystemTime::UNIX_EPOCH.checked_add(Duration::new(s, n)));
        let audio = line.audio.map(Arc::new);
        let entry = Entry::new(line.path.as_ref().into(), line.len, modified, audio);
        found.push((real, entry));
    }
    Ok(found)
}

/// By way of another file, so that a crash never leaves half of one.
pub fn write(file: &Path, roots: &[Root], entries: &[(PathBuf, Entry)]) -> Result<()> {
    let old = previous_folders(file);
    let folders: BTreeMap<String, String> = roots
        .iter()
        .filter_map(|r| {
            // One that is away is still where it was.
            let now = r.dir.as_ref().and_then(|d| d.to_str()).map(str::to_string);
            Some((r.id.clone(), now.or_else(|| old.get(&r.id).cloned())?))
        })
        .collect();
    if let Some(folder) = file.parent().filter(|f| !f.exists()) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(folder)?;
    }
    let half = file.with_extension("tmp");
    let mut options = std::fs::File::options();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = BufWriter::new(options.open(&half)?);
    let head = Head {
        audio_ninja_library: FORMAT,
        version: VERSION.into(),
        folders,
    };
    serde_json::to_writer(&mut out, &head)?;
    for (real, entry) in entries {
        let Some(dir) = head.folders.get(entry.folder()) else {
            continue;
        };
        let real = if plain_path(Path::new(dir), &entry.path) == *real {
            None
        } else if let Some(real) = real.to_str() {
            Some(real.to_string())
        } else {
            continue;
        };
        let modified = entry
            .modified
            .and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| (d.as_secs(), d.subsec_nanos()));
        // Before 1970: it would look changed each time.
        if modified.is_none() && entry.modified.is_some() {
            continue;
        }
        out.write_all(b"\n")?;
        let line = Line {
            path: (&*entry.path).into(),
            real,
            len: entry.len,
            modified,
            audio: entry.audio.as_deref().cloned(),
        };
        serde_json::to_writer(&mut out, &line)?;
    }
    out.write_all(b"\n")?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    std::fs::rename(&half, file)
}

fn previous_folders(file: &Path) -> BTreeMap<String, String> {
    let first = std::fs::File::open(file)
        .ok()
        .and_then(|f| BufReader::new(f).lines().next()?.ok());
    first
        .and_then(|line| serde_json::from_str::<Head>(&line).ok())
        .map(|head| head.folders)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(id: &str, dir: Option<&Path>) -> Root {
        Root {
            id: id.into(),
            dir: dir.map(Path::to_path_buf),
        }
    }

    fn entry(path: &str, audio: bool) -> Entry {
        let audio = audio.then(|| {
            Arc::new(AudioFile {
                tags: audio_ninja::tags::Tags {
                    title: Some("Söng \"1\"".into()),
                    ..Default::default()
                },
                duration_secs: Some(1.25),
                sample_rate: 48_000,
                channels: 2,
                layout: Some("stereo".into()),
                codec: "flac".into(),
            })
        });
        let modified = SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_700);
        Entry::new(path.into(), 42, Some(modified), audio)
    }

    #[test]
    fn what_is_saved_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let (music, nas) = (dir.path().join("music"), dir.path().join("nas"));
        let file = dir.path().join("new/library-index.jsonl");
        let entries = [
            (music.join("a/1.flac"), entry("music/a/1.flac", true)),
            (music.join("a/2.flac"), entry("music/a/2.flac", false)),
            // Behind a link.
            (music.join("a/3.flac"), entry("music/b/3.flac", true)),
            (nas.join("x.flac"), entry("nas/x.flac", true)),
        ];
        let roots = [root("music", Some(&music)), root("nas", Some(&nas))];
        write(&file, &roots, &entries).unwrap();
        assert_eq!(read(&file, &roots, 100).unwrap(), entries);

        // A drive that is away keeps its place, also when it is saved again.
        let away = [root("music", Some(&music)), root("nas", None)];
        assert_eq!(read(&file, &away, 100).unwrap(), entries);
        write(&file, &away, &entries).unwrap();
        assert_eq!(read(&file, &roots, 100).unwrap(), entries);

        // Another folder under the same id, or none.
        let moved = [root("music", Some(&nas))];
        assert!(read(&file, &moved, 100).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_file_gives_what_is_whole() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("library-index.jsonl");
        let roots = [root("music", Some(dir.path()))];
        let entries = [
            (dir.path().join("1.flac"), entry("music/1.flac", true)),
            (dir.path().join("2.flac"), entry("music/2.flac", true)),
        ];
        write(&file, &roots, &entries).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, &text[..text.len() - 20]).unwrap();
        assert_eq!(read(&file, &roots, 100).unwrap(), entries[..1]);

        std::fs::write(&file, "something else").unwrap();
        assert!(read(&file, &roots, 100).is_err());
        let newer = text.replacen("\"audio_ninja_library\":1", "\"audio_ninja_library\":99", 1);
        std::fs::write(&file, newer).unwrap();
        assert!(read(&file, &roots, 100).unwrap().is_empty());

        // What another version could not open gets another try.
        write(
            &file,
            &roots,
            &[(dir.path().join("3.flac"), entry("music/3.flac", false))],
        )
        .unwrap();
        assert_eq!(read(&file, &roots, 100).unwrap().len(), 1);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.replacen(VERSION, "0.0.1", 1)).unwrap();
        assert!(read(&file, &roots, 100).unwrap().is_empty());
    }
}
