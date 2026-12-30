// SPDX-License-Identifier: Apache-2.0

//! Whether a newer Audio Ninja has been released.
//!
//! - `GET /api/v1/updates`: what is known, and how to update this computer.
//! - `POST /api/v1/updates`: turn the automatic check on or off.
//! - `POST /api/v1/updates/check`: ask GitHub now.
//!
//! By itself the daemon asks GitHub for the list of releases a minute after
//! it starts and then once a day, unless that is turned off (`[updates]` in
//! the setup file, or `--no-update-check`). The request says nothing about
//! the user or the setup, not even the version. The releases aren't signed,
//! so nothing is downloaded or installed from here: people are told about
//! the release and how to get it.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tracing::{debug, info};

use crate::api::{error_response, ApiError};
use crate::netstream::http_client;
use crate::AppState;

/// The releases, test versions included. GitHub's "latest release" leaves
/// those out.
pub const GITHUB: &str = "https://api.github.com/repos/mr-u0b0dy/audio-ninja/releases?per_page=30";
/// The page of a release, before its tag.
const PAGE: &str = "https://github.com/mr-u0b0dy/audio-ninja/releases/tag/";

/// After the start of the daemon, so that the network is there.
const FIRST: Duration = Duration::from_secs(60);
/// How often to see whether a check is due. Short, because a computer that
/// slept doesn't count the time.
const LOOK: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// After a check that failed. GitHub's limit also starts again every hour.
const RETRY: Duration = Duration::from_secs(60 * 60);
/// An answer this new is used again instead of asking once more.
const FRESH: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(15);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// `[updates]` in the setup file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatesConfig {
    /// Ask GitHub once a day.
    pub automatic: bool,
}

impl Default for UpdatesConfig {
    fn default() -> Self {
        Self { automatic: true }
    }
}

impl UpdatesConfig {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

// ===== Versions =====

/// Part of what follows the `-` of a test version. Numbers come before words.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Word(String),
}

/// A version in the order of Semantic Versioning 2.0.0, section 11.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    numbers: [u64; 3],
    /// `false` comes first: a test version is older than what it tests.
    finished: bool,
    test: Vec<Part>,
}

impl Version {
    /// `0.2.0`, `0.2.0-rc.1`, with or without a `v` in front.
    fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (numbers, test) = match text.split_once('-') {
            Some((numbers, test)) => (numbers, Some(test)),
            None => (text, None),
        };
        let numbers: Vec<u64> = numbers
            .split('.')
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        let test: Vec<Part> = test
            .map(|t| t.split('.').map(Part::parse).collect::<Option<_>>())
            .unwrap_or_else(|| Some(Vec::new()))?;
        Some(Self {
            numbers: numbers.try_into().ok()?,
            finished: test.is_empty(),
            test,
        })
    }
}

impl Part {
    fn parse(text: &str) -> Option<Self> {
        let ok = !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        ok.then(|| match text.parse() {
            Ok(n) => Part::Number(n),
            Err(_) => Part::Word(text.to_string()),
        })
    }
}

// ===== Releases =====

/// What is used of a release in GitHub's answer.
#[derive(Clone, Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubFile>,
}

#[derive(Clone, Debug, Deserialize)]
struct GitHubFile {
    name: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Found {
    version: Version,
    release: Release,
    files: Vec<String>,
}

/// The newest release for whoever has this version.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Release {
    pub version: String,
    /// Its page on GitHub.
    pub page: String,
    /// When it came out, as GitHub writes it (RFC 3339, UTC).
    pub published_at: Option<String>,
    pub test_version: bool,
}

/// The newest of `releases` for somebody who has `current`. Test versions
/// count only for those who have one.
fn newest(releases: Vec<GitHubRelease>, current: &str) -> Option<Found> {
    let testing = Version::parse(current).is_some_and(|v| !v.finished);
    releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            // Nothing else is let into the address of the page.
            let safe = |c: char| c.is_ascii_alphanumeric() || ".-+".contains(c);
            let version = Version::parse(&r.tag_name).filter(|_| r.tag_name.chars().all(safe))?;
            let test_version = r.prerelease || !version.finished;
            (testing || !test_version).then(|| Found {
                version,
                release: Release {
                    version: r.tag_name.trim_start_matches('v').to_string(),
                    page: format!("{PAGE}{}", r.tag_name),
                    published_at: r.published_at,
                    test_version,
                },
                files: r.assets.into_iter().map(|f| f.name).collect(),
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version))
}

async fn ask(url: &str) -> Result<Vec<GitHubRelease>, String> {
    // GitHub refuses a request without a `User-Agent`.
    let client = http_client(|| {
        reqwest::Client::builder()
            .user_agent("audio-ninja")
            .timeout(TIMEOUT)
    })?;
    let answer = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| {
            debug!("asking GitHub for releases: {e:?}");
            "GitHub can't be reached. The daemon's computer may be offline".to_string()
        })?;
    match answer.status().as_u16() {
        200 => {}
        403 | 429 => {
            return Err(
                "GitHub takes no more requests from this network for now. Try again in an hour"
                    .into(),
            )
        }
        other => return Err(format!("GitHub answered with an error (HTTP {other})")),
    }
    answer.json().await.map_err(|e| {
        debug!("reading GitHub's releases: {e:?}");
        "GitHub's answer can't be read".into()
    })
}

// ===== How to update =====

/// How this daemon came onto the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Installed {
    Deb,
    Rpm,
    Arch,
    /// With the installer for Windows or macOS.
    Installer,
    /// With `cargo install`.
    Source,
    /// From an archive, or in a way nobody told us about.
    Unknown,
}

/// `root` is `/`, or a folder in its place in tests.
fn installed(program: &Path, root: &Path) -> Installed {
    let parent = program.parent().unwrap_or(Path::new(""));
    if program.starts_with("/usr/bin") {
        if root.join("var/lib/dpkg/info/audio-ninja.list").exists() {
            return Installed::Deb;
        }
        // One folder per package, `audio-ninja-0.2.0-1`.
        let arch = std::fs::read_dir(root.join("var/lib/pacman/local")).is_ok_and(|packages| {
            packages.flatten().any(|p| {
                let name = p.file_name();
                let version = name.to_str().and_then(|n| n.strip_prefix("audio-ninja-"));
                version.is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
            })
        });
        if arch {
            return Installed::Arch;
        }
        let rpm = ["usr/lib/sysimage/rpm", "var/lib/rpm"];
        if rpm.iter().any(|d| root.join(d).exists()) {
            return Installed::Rpm;
        }
    } else if parent.ends_with("Audio Ninja.app/Contents/MacOS")
        // Inno Setup's own program, which removes the rest.
        || parent.join("unins000.exe").exists()
    {
        return Installed::Installer;
    } else if parent.ends_with(".cargo/bin") {
        return Installed::Source;
    }
    Installed::Unknown
}

impl Installed {
    /// The file of a release that updates this, on a processor called `arch`
    /// as in [`std::env::consts::ARCH`].
    fn file<'a>(self, files: &'a [String], arch: &str) -> Option<&'a str> {
        let deb = match arch {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => other,
        };
        let end = match self {
            Installed::Deb => format!("_{deb}.deb"),
            Installed::Rpm => format!(".{arch}.rpm"),
            Installed::Arch => format!("-{arch}.pkg.tar.zst"),
            Installed::Installer if cfg!(windows) => "-setup.exe".into(),
            Installed::Installer => ".pkg".into(),
            Installed::Source | Installed::Unknown => return None,
        };
        // The daemon's package, not `audio-ninja-desktop` or `-speaker`.
        let package = matches!(self, Installed::Deb | Installed::Rpm | Installed::Arch);
        // It goes into a command.
        let safe = |c: char| c.is_ascii_alphanumeric() || "._~+-".contains(c);
        files.iter().map(String::as_str).find(|name| {
            let version = name
                .strip_prefix("audio-ninja")
                .and_then(|rest| rest.get(1..))
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
            name.starts_with("audio-ninja")
                && name.ends_with(&end)
                && (version || !package)
                && name.chars().all(safe)
        })
    }

    /// What to do, and a command to do it with if there is one.
    fn guidance(self, file: Option<&str>, window: bool) -> (String, Option<String>) {
        let tool =
            match self {
                Installed::Deb => "apt install",
                Installed::Rpm => "dnf install",
                Installed::Arch => "pacman -U",
                Installed::Installer => {
                    let what = file.unwrap_or("the new installer");
                    return (
                        format!(
                            "Download {what} from the release page on the daemon's computer, and \
                         open it. Your setup stays."
                        ),
                        None,
                    );
                }
                Installed::Source => return (
                    "It was built from the source code on the daemon's computer. Get the newest \
                     code there, and build it again. Your setup stays."
                        .into(),
                    None,
                ),
                Installed::Unknown => {
                    return (
                        "Download the new files for your system from the release page on the \
                     daemon's computer. Stop the daemon, put them in the place of the old ones, \
                     and start it again. Your setup stays."
                            .into(),
                        None,
                    )
                }
            };
        let also = if window {
            " Do the same with the new audio-ninja-desktop."
        } else {
            ""
        };
        match file {
            Some(file) => (
                format!(
                    "Download {file} from the release page on the daemon's computer, and run the \
                     command below in the folder it is in. Your setup stays.{also}"
                ),
                Some(format!("sudo {tool} ./{file}")),
            ),
            None => (
                format!(
                    "Download the new audio-ninja package from the release page on the daemon's \
                     computer, and install it with sudo {tool}. Your setup stays.{also}"
                ),
                None,
            ),
        }
    }
}

// ===== The service =====

#[derive(Debug, Default)]
struct Known {
    automatic: bool,
    found: Option<Found>,
    /// How to update to it, if it is newer: in words, and a command.
    guidance: Option<(String, Option<String>)>,
    /// When GitHub last answered, and when it was last asked.
    answered: Option<SystemTime>,
    asked: Option<SystemTime>,
    /// Why the last check didn't work.
    error: Option<String>,
}

impl Known {
    fn due(&self, now: SystemTime) -> bool {
        let wait = if self.error.is_some() { RETRY } else { EVERY };
        // A clock that was set back says nothing about the time since.
        self.automatic
            && self
                .asked
                .is_none_or(|at| now.duration_since(at).map_or(true, |d| d >= wait))
    }
}

pub struct UpdateService {
    url: String,
    current: String,
    /// `false` with `--no-update-check`.
    allowed: bool,
    known: Mutex<Known>,
    one_at_a_time: tokio::sync::Mutex<()>,
    wake: Notify,
}

impl Default for UpdateService {
    fn default() -> Self {
        Self::new(GITHUB, true)
    }
}

/// `GET /api/v1/updates`, and the `updates` event.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpdatesView {
    /// The version of this daemon.
    pub current: String,
    /// `latest` is newer than `current`.
    pub available: bool,
    /// `null` until GitHub has answered, and while there is no release.
    pub latest: Option<Release>,
    /// How to update this computer, while something newer is out.
    pub guidance: Option<String>,
    pub command: Option<String>,
    /// The daemon asks by itself once a day.
    pub automatic: bool,
    /// `false` if the daemon was started with `--no-update-check`, which
    /// `automatic` can't be turned on against.
    pub automatic_allowed: bool,
    /// When GitHub last answered, in milliseconds since 1970 (UTC).
    pub checked_at_ms: Option<u64>,
    /// Why the last check didn't work.
    pub error: Option<String>,
}

impl UpdateService {
    /// `url` answers like [`GITHUB`]. Without `allowed`, it is asked only on
    /// demand.
    pub fn new(url: &str, allowed: bool) -> Self {
        Self {
            url: url.into(),
            current: env!("CARGO_PKG_VERSION").into(),
            allowed,
            known: Mutex::new(Known {
                automatic: allowed,
                ..Known::default()
            }),
            one_at_a_time: tokio::sync::Mutex::default(),
            wake: Notify::new(),
        }
    }

    /// As if this daemon were version `current`, for tests.
    pub fn at_version(mut self, current: &str) -> Self {
        self.current = current.into();
        self
    }

    pub fn restore(&self, config: &UpdatesConfig) {
        lock(&self.known).automatic = self.allowed && config.automatic;
    }

    fn set_automatic(&self, on: bool) {
        lock(&self.known).automatic = on;
        self.wake.notify_one();
    }

    /// Ask now, unless GitHub has just answered.
    pub async fn check(&self) {
        let _one = self.one_at_a_time.lock().await;
        let now = SystemTime::now();
        {
            let mut known = lock(&self.known);
            let fresh = |at| now.duration_since(at).is_ok_and(|d| d < FRESH);
            if known.error.is_none() && known.answered.is_some_and(fresh) {
                return;
            }
            known.asked = Some(now);
        }
        let answer = ask(&self.url).await;
        let mut known = lock(&self.known);
        match answer {
            Ok(releases) => {
                let found = newest(releases, &self.current);
                let newer = found.as_ref().filter(|f| self.is_newer(f));
                if let Some(Found { release, .. }) = newer.filter(|_| found != known.found) {
                    info!("Audio Ninja {} is out: {}", release.version, release.page);
                }
                known.guidance = newer.map(|f| {
                    // macOS gives the link in /usr/local/bin that somebody started.
                    let program = std::env::current_exe()
                        .and_then(std::fs::canonicalize)
                        .unwrap_or_default();
                    let how = installed(&program, Path::new("/"));
                    let window = Path::new("/usr/bin/audio-ninja-gui").exists();
                    how.guidance(how.file(&f.files, std::env::consts::ARCH), window)
                });
                known.found = found;
                known.answered = Some(SystemTime::now());
                known.error = None;
            }
            Err(e) => {
                debug!("looking for a newer version: {e}");
                known.error = Some(e);
            }
        }
    }

    fn is_newer(&self, found: &Found) -> bool {
        Version::parse(&self.current).is_some_and(|current| found.version > current)
    }

    pub fn view(&self) -> UpdatesView {
        let known = lock(&self.known);
        let (guidance, command) = known.guidance.clone().unzip();
        UpdatesView {
            current: self.current.clone(),
            available: known.guidance.is_some(),
            latest: known.found.as_ref().map(|f| f.release.clone()),
            guidance,
            command: command.flatten(),
            automatic: known.automatic,
            automatic_allowed: self.allowed,
            checked_at_ms: known
                .answered
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64),
            error: known.error.clone(),
        }
    }
}

/// Check by itself from now on, while that is turned on.
pub fn start(state: &AppState) {
    let updates = state.updates.clone();
    tokio::spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            let due = lock(&updates.known).due(SystemTime::now());
            if due {
                updates.check().await;
            }
            tokio::select! {
                () = tokio::time::sleep(LOOK) => {}
                () = updates.wake.notified() => {}
            }
        }
    });
}

// ===== API =====

/// GET /api/v1/updates
pub async fn get_updates(State(state): State<AppState>) -> Json<UpdatesView> {
    Json(state.updates.view())
}

#[derive(Debug, Deserialize)]
pub struct UpdatesRequest {
    automatic: bool,
}

/// POST /api/v1/updates
pub async fn set_updates(
    State(state): State<AppState>,
    Json(request): Json<UpdatesRequest>,
) -> Result<Json<UpdatesView>, ApiError> {
    let automatic = request.automatic;
    if automatic && !state.updates.allowed {
        return Err(error_response(
            StatusCode::CONFLICT,
            "the daemon was started with --no-update-check",
        ));
    }
    state.updates.set_automatic(automatic);
    state
        .remember(move |c| c.updates = UpdatesConfig { automatic })
        .await;
    Ok(Json(state.updates.view()))
}

/// POST /api/v1/updates/check
pub async fn check_updates(State(state): State<AppState>) -> Json<UpdatesView> {
    // On its own, so that a client that hangs up doesn't stop it half way.
    let updates: Arc<UpdateService> = state.updates.clone();
    let _ = tokio::spawn(async move { updates.check().await }).await;
    state.events.nudge();
    Json(state.updates.view())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    fn release(tag: &str, prerelease: bool) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag.into(),
            draft: false,
            prerelease,
            published_at: None,
            assets: Vec::new(),
        }
    }

    #[test]
    fn test_versions_in_order() {
        let order = [
            "0.2.0-alpha",
            "0.2.0-rc.1",
            "0.2.0-rc.1.1",
            "0.2.0-rc.2",
            "0.2.0-rc.10",
            "0.2.0",
            "0.2.1-1",
            "0.2.1-rc.1",
            "0.2.1",
            "0.10.0",
            "1.0.0",
        ];
        for pair in order.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{pair:?}");
        }
        assert_eq!(v("v0.2.0+build.5"), v("0.2.0"));
        for bad in [
            "",
            "v",
            "nightly",
            "0.2",
            "0.2.0.1",
            "0.2.x",
            "0.2.0-",
            "0.2.0-rc/1",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert!(Version::parse(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn test_test_versions_are_for_those_who_have_one() {
        let all = || {
            vec![
                release("v0.3.0-rc.2", true),
                release("v0.2.0", false),
                release("nightly", false),
                release("v0.3.0-rc.10", true),
                GitHubRelease {
                    draft: true,
                    ..release("v9.0.0", false)
                },
            ]
        };
        let newest = |all, current| newest(all, current).map(|f| f.release.version);
        assert_eq!(newest(all(), "0.2.0").as_deref(), Some("0.2.0"));
        assert_eq!(newest(all(), "0.2.0-rc.1").as_deref(), Some("0.3.0-rc.10"));
        // Marked as a test version on GitHub only.
        assert_eq!(newest(vec![release("v0.3.0", true)], "0.2.0"), None);
        assert_eq!(newest(Vec::new(), "0.2.0-rc.1"), None);

        // A finished version is newer than its test versions.
        let mut all = all();
        all.push(release("v0.3.0", false));
        assert_eq!(newest(all, "0.3.0-rc.10").as_deref(), Some("0.3.0"));
    }

    #[test]
    fn test_a_check_is_due_once_a_day_and_sooner_after_a_failure() {
        let now = SystemTime::now();
        let hours = |h: u64| Some(now - Duration::from_secs(h * 60 * 60));
        let known = |asked, error: Option<&str>| Known {
            automatic: true,
            asked,
            error: error.map(Into::into),
            ..Known::default()
        };
        assert!(known(None, None).due(now));
        assert!(!known(hours(23), None).due(now));
        assert!(known(hours(24), None).due(now));
        assert!(!known(hours(0), Some("offline")).due(now));
        assert!(known(hours(1), Some("offline")).due(now));
        // The clock was set back.
        assert!(known(Some(now + EVERY), None).due(now));
        let off = Known {
            automatic: false,
            ..known(None, None)
        };
        assert!(!off.due(now));
    }

    #[test]
    fn test_finds_out_how_it_was_installed() {
        let root = tempfile::tempdir().unwrap();
        let program = Path::new("/usr/bin/audio-ninja-daemon");
        let make = |path: &str| {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        };
        assert_eq!(installed(program, root.path()), Installed::Unknown);
        make("var/lib/rpm/rpmdb.sqlite");
        assert_eq!(installed(program, root.path()), Installed::Rpm);
        // Another package of ours on Arch isn't this one.
        make("var/lib/pacman/local/audio-ninja-speaker-0.2.0-1/desc");
        assert_eq!(installed(program, root.path()), Installed::Rpm);
        make("var/lib/pacman/local/audio-ninja-0.2.0rc.1-1/desc");
        assert_eq!(installed(program, root.path()), Installed::Arch);
        make("var/lib/dpkg/info/audio-ninja.list");
        assert_eq!(installed(program, root.path()), Installed::Deb);

        // A copy of one's own on the same computer.
        for (path, how) in [
            ("/home/a/.cargo/bin/audio-ninja-daemon", Installed::Source),
            ("/usr/local/bin/audio-ninja-daemon", Installed::Unknown),
            (
                "/Applications/Audio Ninja.app/Contents/MacOS/audio-ninja-daemon",
                Installed::Installer,
            ),
        ] {
            assert_eq!(installed(Path::new(path), root.path()), how, "{path}");
        }
        make("Audio Ninja/unins000.exe");
        let windows = root.path().join("Audio Ninja/audio-ninja-daemon.exe");
        assert_eq!(installed(&windows, root.path()), Installed::Installer);
    }

    #[test]
    fn test_names_the_file_and_the_command() {
        let files: Vec<String> = [
            "audio-ninja-desktop_0.3.0-1_amd64.deb",
            "audio-ninja-speaker-0.3.0-1.x86_64.rpm",
            "audio-ninja_0.3.0-1_arm64.deb",
            "audio-ninja_0.3.0-1_amd64.deb",
            "audio-ninja-0.3.0-1.x86_64.rpm",
            "audio-ninja-0.3.0-1.aarch64.rpm",
            "audio-ninja-0.3.0-1-x86_64.pkg.tar.zst",
            "audio-ninja-macos.pkg",
            "audio-ninja-windows-x86_64-setup.exe",
            "checksums.txt",
        ]
        .map(String::from)
        .into();
        let command = |how: Installed, arch| how.guidance(how.file(&files, arch), false).1;
        assert_eq!(
            command(Installed::Deb, "x86_64").as_deref(),
            Some("sudo apt install ./audio-ninja_0.3.0-1_amd64.deb")
        );
        assert_eq!(
            command(Installed::Deb, "aarch64").as_deref(),
            Some("sudo apt install ./audio-ninja_0.3.0-1_arm64.deb")
        );
        assert_eq!(
            command(Installed::Rpm, "aarch64").as_deref(),
            Some("sudo dnf install ./audio-ninja-0.3.0-1.aarch64.rpm")
        );
        assert_eq!(
            command(Installed::Arch, "x86_64").as_deref(),
            Some("sudo pacman -U ./audio-ninja-0.3.0-1-x86_64.pkg.tar.zst")
        );
        let installer = Installed::Installer;
        let (text, command) = installer.guidance(installer.file(&files, "x86_64"), false);
        let file = if cfg!(windows) { "-setup.exe" } else { ".pkg" };
        assert!(text.contains(file) && command.is_none(), "{text}");

        // A release without a file for this computer, or with a strange one.
        assert_eq!(Installed::Arch.file(&files, "aarch64"), None);
        let strange = ["audio-ninja_1;reboot_amd64.deb".to_string()];
        assert_eq!(Installed::Deb.file(&strange, "x86_64"), None);
        let (text, command) = Installed::Deb.guidance(None, true);
        assert!(text.contains("audio-ninja-desktop") && command.is_none());
    }
}
