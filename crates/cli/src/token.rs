// SPDX-License-Identifier: Apache-2.0

//! The daemon's API token: finding it for requests, and `audio-ninja token`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::Subcommand;

use crate::ApiClient;

/// Name of the daemon's token file, next to its setup file.
pub const TOKEN_FILE_NAME: &str = "api-token";

#[derive(Subcommand, Debug)]
pub enum TokenCommands {
    /// Print the API token other devices need (read from this computer)
    Show {
        /// Token file [default: next to the daemon's default setup file]
        #[arg(long, value_name = "FILE")]
        file: Option<PathBuf>,
    },
    /// Make a new API token on the daemon; the old one stops working
    Rotate,
}

/// Where the daemon keeps its token when it uses its default setup file.
pub fn default_token_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("audio-ninja").join(TOKEN_FILE_NAME))
}

/// Whether the daemon URL points at this computer.
pub fn is_local_url(url: &str) -> bool {
    let Some(host) = reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
    else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.to_canonical().is_loopback())
}

fn read_token(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let token = text.trim();
            Ok((!token.is_empty()).then(|| token.to_string()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// The token to send: the one given (`--token` or `AUDIO_NINJA_TOKEN`), or,
/// for a daemon on this computer, the daemon's token file if it exists. The
/// local file is never sent to another host.
pub fn resolve(explicit: Option<String>, daemon_url: &str) -> Option<String> {
    explicit
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(|| {
            if !is_local_url(daemon_url) {
                return None;
            }
            default_token_path().and_then(|p| read_token(&p).ok().flatten())
        })
}

pub async fn run(client: &ApiClient, cmd: TokenCommands) -> Result<()> {
    match cmd {
        TokenCommands::Show { file } => {
            let path = file
                .or_else(default_token_path)
                .context("this platform has no config directory; pass --file")?;
            match read_token(&path)? {
                Some(token) => println!("{token}"),
                None => anyhow::bail!(
                    "no API token in {} yet. The daemon makes one the first time it starts \
                     with remote access on (--bind 0.0.0.0, or bind under [api] in its setup file)",
                    path.display()
                ),
            }
        }
        TokenCommands::Rotate => {
            let body = client.post("/auth/token/rotate", None).await?;
            let token = body["token"]
                .as_str()
                .context("the daemon did not return a token")?;
            println!("{token}");
            if body["saved"] == false {
                eprintln!(
                    "The daemon runs without a setup file, so this token is lost when it stops."
                );
            }
            eprintln!("Devices that used the old token need this one now.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_urls_are_recognised() {
        for url in [
            "http://127.0.0.1:8080",
            "http://localhost:8080",
            "http://LOCALHOST",
            "http://[::1]:8080",
            "http://127.0.0.2:8080",
        ] {
            assert!(is_local_url(url), "{url}");
        }
        for url in [
            "http://192.168.1.20:8080",
            "http://audio-box.local:8080",
            "http://localhost.example.com",
            "not a url",
        ] {
            assert!(!is_local_url(url), "{url}");
        }
    }

    #[test]
    fn an_explicit_token_wins() {
        assert_eq!(
            resolve(Some(" abc \n".into()), "http://192.168.1.20:8080").as_deref(),
            Some("abc")
        );
    }

    #[test]
    fn the_local_file_is_not_sent_to_another_host() {
        assert_eq!(resolve(None, "http://192.168.1.20:8080"), None);
        assert_eq!(resolve(Some("  ".into()), "http://192.168.1.20:8080"), None);
    }

    #[test]
    fn token_files_are_trimmed_and_may_be_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(TOKEN_FILE_NAME);
        assert_eq!(read_token(&path).unwrap(), None);
        std::fs::write(&path, "abc\n").unwrap();
        assert_eq!(read_token(&path).unwrap().as_deref(), Some("abc"));
        std::fs::write(&path, "\n").unwrap();
        assert_eq!(read_token(&path).unwrap(), None);
    }
}
