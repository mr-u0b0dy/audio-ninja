// SPDX-License-Identifier: Apache-2.0

//! Setting the broadcast up, and up again when Bluetooth or the sound server
//! was started again.

use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::json;
use tokio::sync::Notify;
use tracing::{debug, info, warn};
use zbus::Connection;

use super::bluez::Bluez;
use super::{Broadcast, Quality, State};
use crate::input::InputError;
use crate::system_audio::{join, part, play_on, sides, suspend, Playback, Sides, AURACAST};

/// Below the user's `wireplumber` directory.
const FILE: &str = "wireplumber.conf.d/51-audio-ninja-auracast.conf";
/// How often to see whether all is well, and whether it is well again.
const LOOK: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(1);
/// The sound server needs this many looks for its outputs after it was started.
const SETTLES_IN: u32 = 20;
/// The kernel ends a broadcast about four seconds after the last one who used it.
const ENDS_IN: Duration = Duration::from_secs(5);
const RATE: u32 = 48_000;

fn file() -> Result<PathBuf, String> {
    let dir = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let dir = dir.filter(|d| d.is_absolute());
    dir.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))
        .map(|d| d.join("wireplumber").join(FILE))
        .ok_or_else(|| "The user of the daemon has no home directory.".into())
}

/// What WirePlumber reads. JSON is a part of its language.
fn told(broadcast: &Broadcast) -> String {
    let preset = match broadcast.quality {
        Quality::Standard => "24_2_2",
        Quality::High => "48_2_2",
    };
    // Each side is a stream of its own, as receivers expect it: an earbud
    // only takes one. The metadata says that it is media.
    let side = |channel: u32| {
        json!({
            "qos_preset": preset,
            "audio_channel_allocation": channel,
            "metadata": [{ "type": 2, "value": [4, 0] }],
        })
    };
    // No "adapter": PipeWire 1.6 reads that one wrongly.
    let config = json!([{
        "broadcast_code": broadcast.code.as_deref().unwrap_or_default(),
        "encryption": broadcast.code.is_some(),
        "sync_factor": 2,
        "bis": [side(1), side(2)],
    }]);
    // Or the computer's own sound goes there, as to any new Bluetooth speaker.
    let rules = json!([{
        "matches": [{ "node.name": "~bluez_output.00_00_00_00_00_00.*" }],
        "actions": { "update-props": { "priority.session": 0 } },
    }]);
    format!(
        "# Written by Audio Ninja, which broadcasts with Auracast. It is removed when you turn\n\
         # the broadcast off there.\n\
         monitor.bluez.properties = {{ \"bluez5.bcast_source.config\": {config} }}\n\
         monitor.bluez.rules = {rules}\n"
    )
}

/// False if `path` said that already. The code is in it: only for the user.
fn write(path: &Path, text: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = path.with_extension("tmp");
    match std::fs::remove_file(&new) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    let mut file = options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&new, path)?;
    Ok(true)
}

/// WirePlumber reads its files only when it starts. What plays stops for a
/// moment.
fn restart() -> Result<(), String> {
    let done = Command::new("systemctl")
        .args(["--user", "restart", "wireplumber.service"])
        .output();
    let why = match done {
        Ok(out) if out.status.success() => return Ok(()),
        Ok(out) => String::from_utf8_lossy(&out.stderr).trim().to_string(),
        Err(e) => e.to_string(),
    };
    warn!("WirePlumber wasn't started again: {why}");
    Err("The sound system has to start again first. Log out of this computer and in again.".into())
}

/// Remove the file, and the broadcast's outputs with it.
fn forget() {
    let gone = match file().map(std::fs::remove_file) {
        Ok(Ok(())) => restart(),
        Ok(Err(e)) if e.kind() == ErrorKind::NotFound => Ok(()),
        Ok(Err(e)) => Err(format!("its settings could not be removed: {e}")),
        Err(e) => Err(e),
    };
    if let Err(e) = gone {
        warn!("The Auracast broadcast is off, but {e}");
    }
}

/// A broadcast, until [`Broadcaster::stop`].
pub struct Broadcaster {
    state: Arc<Mutex<State>>,
    stop: Arc<Notify>,
    forget: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Broadcaster {
    /// `changed`: the user has just asked for it, so the computer's sound may stop
    /// for a moment. It begins after `before`, an earlier one that ends.
    pub fn start(broadcast: Broadcast, changed: bool, before: Option<JoinHandle<()>>) -> Self {
        let state = Arc::new(Mutex::new(State::Starting));
        let stop = Arc::new(Notify::new());
        let forgets = Arc::new(AtomicBool::new(false));
        let work = Work {
            broadcast,
            restart: changed,
            ..Work::default()
        };
        let thread = {
            let (state, stop, forgets) = (state.clone(), stop.clone(), forgets.clone());
            let named = std::thread::Builder::new().name("auracast".into());
            named.spawn(move || {
                if let Some(before) = before {
                    let _ = before.join();
                }
                run(work, &state, &stop);
                if forgets.load(Ordering::Acquire) {
                    forget();
                }
            })
        };
        if let Err(e) = &thread {
            set(&state, State::Problem(e.to_string()));
        }
        Self {
            state,
            stop,
            forget: forgets,
            thread: thread.ok(),
        }
    }

    pub fn state(&self) -> State {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.clone()
    }

    /// Go off the air, which takes some seconds, and with `forget` also remove what
    /// stays on the computer: the two outputs, and a file that only the user can
    /// read, with the code in it.
    pub fn stop(mut self, forget: bool) -> Option<JoinHandle<()>> {
        self.forget.store(forget, Ordering::Release);
        self.stop.notify_one();
        self.thread.take()
    }
}

fn set(state: &Mutex<State>, new: State) {
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    if *state != new {
        match &new {
            State::OnAir => info!("The Auracast broadcast is on the air"),
            State::Problem(why) => warn!("No Auracast broadcast: {why}"),
            State::Starting => {}
        }
        *state = new;
    }
}

fn run(mut work: Work, state: &Mutex<State>, stop: &Notify) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(e) => return set(state, State::Problem(e.to_string())),
    };
    runtime.block_on(async {
        loop {
            let now = work.step().await.unwrap_or_else(State::Problem);
            let wait = if now == State::OnAir { LOOK } else { RETRY };
            set(state, now);
            tokio::select! {
                () = stop.notified() => break,
                () = tokio::time::sleep(wait) => {}
            }
        }
        drop(work.silence.take());
        if let Some(bluez) = &work.bluez {
            end(bluez).await;
        }
    });
}

/// What is set up so far.
#[derive(Default)]
struct Work {
    broadcast: Broadcast,
    restart: bool,
    bluez: Option<Bluez>,
    /// How often PipeWire was asked for its outputs in vain.
    asked: u32,
    /// Plays silence.
    silence: Option<Playback>,
}

impl Work {
    async fn step(&mut self) -> Result<State, String> {
        if let Some(bluez) = &self.bluez {
            if bluez.is_gone().await {
                self.bluez = None;
                self.silence = None;
            }
        }
        if self.bluez.is_none() {
            let bus = Connection::system().await;
            let bus = bus.map_err(|e| format!("Bluetooth can't be reached: {e}"))?;
            let mut bluez = Bluez::find(&bus).await?;
            // What a daemon that was killed left.
            if part().is_ok_and(|was_there| was_there) {
                end(&bluez).await;
            }
            self.write()?;
            self.asked = 0;
            bluez.announce(&self.broadcast).await?;
            self.bluez = Some(bluez);
        }
        let Some(bluez) = &self.bluez else {
            return Ok(State::Starting);
        };
        let Some(sides) = outputs_of(bluez)? else {
            self.silence = None;
            self.asked += 1;
            if self.asked < SETTLES_IN {
                return Ok(State::Starting);
            }
            return Err(
                "PipeWire has no outputs for the broadcast. Turn it off and on again, or \
                        log out of this computer and in again."
                    .into(),
            );
        };
        self.asked = 0;
        join(&sides).map_err(|e| format!("PipeWire can't join the two sides: {e}"))?;
        if self.silence.is_none() {
            let silence = play_on(
                AURACAST.into(),
                RATE,
                2,
                Box::new(|out, _| out.fill(0.0)),
                Box::new(|why| debug!("the broadcast lost its output: {why}")),
            );
            self.silence = Some(silence.map_err(|e| e.to_string())?);
        }
        Ok(match sides.on_air {
            true => State::OnAir,
            false => State::Starting,
        })
    }

    /// Only once the adapter is known to be able to.
    fn write(&mut self) -> Result<(), String> {
        let new = write(&file()?, &told(&self.broadcast))
            .map_err(|e| format!("The broadcast's settings could not be written: {e}"))?;
        if new || self.restart {
            self.restart = true;
            restart()?;
            self.restart = false;
        }
        Ok(())
    }
}

/// Go off the air, and wait until it is. The announcement has to stay until then.
///
/// Linux 7.0 never ends a broadcast of two streams: it keeps one for whoever wants it
/// back, and then refuses a broadcast that isn't the same. Only the adapter's own
/// switch helps.
async fn end(bluez: &Bluez) {
    let _ = part();
    if let Ok(Some(sides)) = outputs_of(bluez) {
        let _ = suspend(&sides);
    }
    if tokio::time::timeout(ENDS_IN, bluez.over()).await.is_err() {
        info!("The broadcast didn't end: switching Bluetooth off and on");
        if let Err(e) = bluez.start_again().await {
            warn!("Bluetooth wasn't switched off and on: {e}");
        }
    }
}

fn outputs_of(bluez: &Bluez) -> Result<Option<Sides>, String> {
    sides(&bluez.adapter).map_err(|e| match e {
        InputError::BackendError(why) => why,
        busy => {
            debug!("{busy}");
            "The sound system doesn't answer.".into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patio(code: Option<&str>, quality: Quality) -> Broadcast {
        Broadcast {
            name: "Patio".into(),
            code: code.map(Into::into),
            quality,
        }
    }

    #[test]
    fn test_what_wireplumber_is_told() {
        let text = told(&patio(None, Quality::Standard));
        assert!(text.contains(r#""encryption":false"#), "{text}");
        assert!(text.contains(r#""broadcast_code":"""#), "{text}");
        assert_eq!(text.matches("24_2_2").count(), 2);
        assert!(!text.contains("adapter\""));

        let text = told(&patio(Some("a\"b\\c"), Quality::High));
        assert!(text.contains(r#""encryption":true"#), "{text}");
        assert!(text.contains(r#""broadcast_code":"a\"b\\c""#), "{text}");
        assert_eq!(text.matches("48_2_2").count(), 2);
        for side in 1..=2 {
            let side = format!("\"audio_channel_allocation\":{side},");
            assert!(text.contains(&side), "{text}");
        }
    }

    #[test]
    fn test_the_file_is_the_users_own_and_written_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wireplumber").join(FILE);
        assert!(write(&path, "one").unwrap());
        assert!(!write(&path, "one").unwrap(), "nothing to start again for");
        assert!(write(&path, "two").unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let all = std::fs::read_dir(path.parent().unwrap()).unwrap();
        assert_eq!(all.count(), 1, "no other file is left");
    }
}
