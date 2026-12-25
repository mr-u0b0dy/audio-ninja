// SPDX-License-Identifier: Apache-2.0

//! Library paths, and the checks that keep them inside their folder.
//!
//! A library path is `<folder id>/<sub folder>/<file>`. It comes from the
//! network, so every part must be one plain name, and what it leads to,
//! with symbolic links followed, must still be inside the folder.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// File extensions the library lists and accepts (what the engine plays).
pub const EXTENSIONS: [&str; 10] = [
    "aac", "flac", "iamf", "m4a", "mp3", "mp4", "oga", "ogg", "opus", "wav",
];

/// Why a library path leads nowhere.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("{0:?} is not a library path")]
    Invalid(String),
    /// Also what a path that leads out of its folder gets, so that an answer
    /// says nothing about what is outside.
    #[error("{0:?} is not in the library")]
    NotFound(String),
}

/// Whether `name` is one plain file or folder name: no separator, no `.` or
/// `..`, not hidden, no control character, and on Windows no drive or stream.
pub fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\' || (cfg!(windows) && c == ':'))
}

/// Split a library path into the folder id and the names below it.
pub fn split(path: &str) -> Result<(&str, Vec<&str>), PathError> {
    let mut names = path.split('/');
    let id = names.next().unwrap_or_default();
    let rest: Vec<&str> = names.collect();
    if !is_plain_name(id) || !rest.iter().all(|n| is_plain_name(n)) {
        return Err(PathError::Invalid(path.into()));
    }
    Ok((id, rest))
}

/// The real path of `names` below `root`. `None` when it does not exist or
/// is not inside `root` once links are followed.
pub fn resolve(root: &Path, names: &[&str]) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let mut path = root.clone();
    path.extend(names);
    let real = path.canonicalize().ok()?;
    real.starts_with(&root).then_some(real)
}

/// Whether the library shows and accepts files with this name.
pub fn is_audio_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// A name without its extension.
pub fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// Order names as people do: `2` before `10`, capitals beside small letters.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let digits = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut n = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        if !(n.is_empty() && c == '0') {
                            n.push(c);
                        }
                    }
                    n
                };
                let (m, n) = (digits(&mut x), digits(&mut y));
                match m.len().cmp(&n.len()).then_with(|| m.cmp(&n)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(c), Some(d)) => {
                match c.to_lowercase().cmp(d.to_lowercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Why a name cannot be given to an upload.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("{0:?} is not a file name")]
    NotPlain(String),
    #[error("{0:?} is not a file type that can be played; send one of: {list}", list = EXTENSIONS.join(", "))]
    NotAudio(String),
}

/// The name an uploaded file is stored under, from the name the sender gave:
/// refused if it is not one plain name, otherwise made safe for every file
/// system.
pub fn upload_name(given: &str) -> Result<String, NameError> {
    // First, so that a name from a phone may hold what Windows does not take.
    let name = given
        .trim()
        .replace(['<', '>', ':', '"', '|', '?', '*'], "_");
    if !is_plain_name(&name) {
        return Err(NameError::NotPlain(given.into()));
    }
    if !is_audio_name(&name) {
        return Err(NameError::NotAudio(given.into()));
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name.as_str(), ""));
    let mut out = String::new();
    for c in stem.chars() {
        // Most file systems take 255 bytes; leave room for " (2)".
        if out.len() + c.len_utf8() > 180 {
            break;
        }
        out.push(c);
    }
    let out = out.trim_end_matches([' ', '.']);
    let reserved = {
        let base = out.split('.').next().unwrap_or("").to_ascii_uppercase();
        let port = |p: &str| {
            base.strip_prefix(p)
                .is_some_and(|n| n.chars().count() == 1 && !n.contains('0'))
        };
        ["CON", "PRN", "AUX", "NUL"].contains(&base.trim_end()) || port("COM") || port("LPT")
    };
    let prefix = if reserved || out.is_empty() { "_" } else { "" };
    Ok(format!("{prefix}{out}.{}", ext.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_make_a_path() {
        assert_eq!(split("music").unwrap(), ("music", vec![]));
        assert_eq!(
            split("music/An Album/01 – Song.flac").unwrap(),
            ("music", vec!["An Album", "01 – Song.flac"])
        );
        for bad in [
            "",
            "/",
            "/etc/passwd",
            "music/",
            "music//a.flac",
            "music/..",
            "music/../../etc",
            "../music",
            "music/./a.flac",
            "music/.ssh",
            "music\\..\\x.flac",
            "music/a\0.flac",
            "music/a\n.flac",
        ] {
            assert_eq!(split(bad), Err(PathError::Invalid(bad.into())), "{bad:?}");
        }
        assert_eq!(split("music/C:").is_err(), cfg!(windows));
    }

    #[test]
    fn upload_names_are_plain_and_portable() {
        assert_eq!(upload_name(" Söng.FLAC ").unwrap(), "Söng.flac");
        assert_eq!(upload_name("What? 1:2.mp3").unwrap(), "What_ 1_2.mp3");
        assert_eq!(upload_name("end. .mp3").unwrap(), "end.mp3");
        assert_eq!(upload_name("con.mp3").unwrap(), "_con.mp3");
        assert_eq!(upload_name("LPT1.x.wav").unwrap(), "_LPT1.x.wav");
        assert_eq!(upload_name("comet.wav").unwrap(), "comet.wav");
        assert!(
            upload_name(&format!("{}.ogg", "ü".repeat(400)))
                .unwrap()
                .len()
                < 200
        );
        for bad in [
            "",
            "..",
            "../a.flac",
            "a/b.flac",
            "a\\b.flac",
            ".flac",
            ".hidden.flac",
            "a\0.flac",
            "a.zip",
            "a.flac.zip",
            "a.tar.gz",
            "a.sh",
            "flac",
            "a.",
        ] {
            assert!(upload_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn names_sort_as_people_expect() {
        let mut names = vec!["10 b", "2 a", "B", "a", "02 a", "1", "a10x", "a9x"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["1", "02 a", "2 a", "10 b", "a", "a9x", "a10x", "B"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_folder_lead_nowhere() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let (root, outside) = (dir.path().join("music"), dir.path().join("private"));
        std::fs::create_dir_all(root.join("album")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("s.flac"), b"x").unwrap();
        std::fs::write(root.join("album/a.flac"), b"x").unwrap();
        symlink(&outside, root.join("out")).unwrap();
        symlink(outside.join("s.flac"), root.join("s.flac")).unwrap();
        symlink(root.join("album"), root.join("same")).unwrap();
        // A sibling whose name starts like the root is outside too.
        std::fs::create_dir(dir.path().join("music2")).unwrap();
        symlink(dir.path().join("music2"), root.join("two")).unwrap();

        assert!(resolve(&root, &[]).is_some());
        assert!(resolve(&root, &["album", "a.flac"]).is_some());
        assert_eq!(
            resolve(&root, &["same", "a.flac"]),
            resolve(&root, &["album", "a.flac"])
        );
        for out in [&["out"][..], &["out", "s.flac"], &["s.flac"], &["two"]] {
            assert_eq!(resolve(&root, out), None, "{out:?}");
        }
        assert_eq!(resolve(&root, &["missing"]), None);
    }
}
