// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja-gui --start-daemon`: how the Windows and macOS installers start the
//! daemon at login. It has no window, writes what it says into a file, and takes options
//! from the same `daemon.env` as the service of the Linux packages.

use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::process::{Command, Stdio};

/// The options in a `daemon.env`: `DAEMON_OPTIONS='--speaker-port 4850'`. Like systemd,
/// the last line counts, and spaces part the options.
fn options(env: &str) -> Vec<String> {
    let value = env
        .lines()
        .filter_map(|line| line.trim().strip_prefix("DAEMON_OPTIONS="))
        .next_back()
        .unwrap_or_default()
        .trim();
    let bare = ['\'', '"']
        .iter()
        .find_map(|&q| value.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(value);
    bare.split_whitespace().map(str::to_owned).collect()
}

/// Starts the daemon next to this program. On Unix it takes this process's place, so
/// that whoever started this can watch and stop it; on Windows it goes on alone.
pub fn start_daemon() -> Result<()> {
    let missing = || Error::new(ErrorKind::NotFound, "no folder for this person's data");
    let env = dirs::config_dir().ok_or_else(missing)?;
    let env = env.join("audio-ninja").join("daemon.env");
    let options = match std::fs::read_to_string(env) {
        Ok(text) => options(&text),
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };

    let data = dirs::data_local_dir()
        .ok_or_else(missing)?
        .join("audio-ninja");
    std::fs::create_dir_all(&data)?;
    let log = File::create(data.join("daemon.log"))?;

    let name = format!("audio-ninja-daemon{}", std::env::consts::EXE_SUFFIX);
    let mut daemon = Command::new(std::env::current_exe()?.with_file_name(name));
    daemon
        .args(options)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    run(daemon)
}

#[cfg(unix)]
fn run(mut daemon: Command) -> Result<()> {
    use std::os::unix::process::CommandExt;
    Err(daemon.exec())
}

#[cfg(windows)]
fn run(mut daemon: Command) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    daemon.creation_flags(CREATE_NO_WINDOW).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_options_as_systemd_reads_them() {
        let ports = ["--speaker-port", "4850", "--verbose"];
        for env in [
            "DAEMON_OPTIONS='--speaker-port 4850 --verbose'",
            "DAEMON_OPTIONS=\"--speaker-port 4850  --verbose\"\r\n",
            "# mine\nDAEMON_OPTIONS=--old\n  DAEMON_OPTIONS=--speaker-port 4850 --verbose \nOTHER=1\n",
        ] {
            assert_eq!(options(env), ports, "{env}");
        }
        for env in [
            "",
            "DAEMON_OPTIONS=",
            "DAEMON_OPTIONS=''",
            "#DAEMON_OPTIONS=--a",
        ] {
            assert!(options(env).is_empty(), "{env}");
        }
    }
}
