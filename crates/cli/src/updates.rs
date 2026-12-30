// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja updates`: whether a newer version is out, and how to get it.

use std::io::IsTerminal;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum UpdateCommands {
    /// Show what the daemon knows, and how to update its computer
    Status {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Ask GitHub now
    Check {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Let the daemon ask GitHub once a day
    On,
    /// Stop that. `updates check` still works
    Off,
}

/// "just now", "5 minutes ago", "3 hours ago", "2 days ago".
fn ago(at_ms: u64, now: SystemTime) -> String {
    let past = now
        .duration_since(UNIX_EPOCH + Duration::from_millis(at_ms))
        .unwrap_or_default();
    let (n, unit) = match past.as_secs() / 60 {
        0 => return "just now".into(),
        m @ 1..60 => (m, "minute"),
        m @ 60..1440 => (m / 60, "hour"),
        m => (m / 1440, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

fn describe(v: &Value, now: SystemTime) -> String {
    let text = |key: &str| v[key].as_str().unwrap_or_default().to_string();
    let current = text("current");
    let latest = &v["latest"];
    let mut lines = Vec::new();
    if v["available"] == true {
        lines.push(format!(
            "Audio Ninja {} is out. The daemon has {current}.",
            latest["version"].as_str().unwrap_or("?")
        ));
        lines.push(text("guidance"));
        if let Some(command) = v["command"].as_str() {
            lines.push(format!("\n    {command}\n"));
        }
        lines.push(format!(
            "Release page: {}",
            latest["page"].as_str().unwrap_or("?")
        ));
    } else if latest.is_object() {
        lines.push(format!("Audio Ninja {current} is up to date."));
    } else if v["checked_at_ms"].is_u64() {
        lines.push(format!(
            "There is no release to update to yet. The daemon has {current}."
        ));
    } else {
        lines.push(format!(
            "Not known yet. The daemon has {current}; `audio-ninja updates check` asks now."
        ));
    }
    if let Some(at) = v["checked_at_ms"].as_u64() {
        lines.push(format!("Last answer from GitHub: {}", ago(at, now)));
    }
    if let Some(error) = v["error"].as_str() {
        lines.push(format!("The last check didn't work: {error}."));
    }
    lines.push(if v["automatic"] == true {
        "The daemon asks once a day. `audio-ninja updates off` stops that.".into()
    } else if v["automatic_allowed"] == false {
        "The daemon doesn't ask by itself: it was started with --no-update-check.".into()
    } else {
        "The daemon doesn't ask by itself. `audio-ninja updates on` turns that on.".to_string()
    });
    lines.join("\n")
}

pub async fn run(client: &ApiClient, cmd: UpdateCommands) -> Result<()> {
    let (v, as_json) = match cmd {
        UpdateCommands::Status { json } => (client.get("/updates").await?, json),
        UpdateCommands::Check { json } => {
            let v = client.post("/updates/check", None).await?;
            if let Some(error) = v["error"].as_str().filter(|_| !json) {
                bail!("{error}");
            }
            (v, json)
        }
        UpdateCommands::On => {
            let on = json!({ "automatic": true });
            client.post("/updates", Some(on)).await?;
            println!("The daemon asks GitHub once a day for a newer version.");
            return Ok(());
        }
        UpdateCommands::Off => {
            let off = json!({ "automatic": false });
            client.post("/updates", Some(off)).await?;
            println!("The daemon doesn't ask GitHub by itself any more.");
            return Ok(());
        }
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        println!("{}", describe(&v, SystemTime::now()));
    }
    Ok(())
}

/// One line beside another command's result, for a person and not a script,
/// if a newer version is known.
pub async fn mention(client: &ApiClient) {
    if !std::io::stderr().is_terminal() {
        return;
    }
    // An older daemon has no answer to this.
    let Ok(v) = client.get("/updates").await else {
        return;
    };
    if v["available"] == true {
        eprintln!(
            "Audio Ninja {} is out: see `audio-ninja updates status`",
            v["latest"]["version"].as_str().unwrap_or("?")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn said(change: Value) -> String {
        let mut v = json!({
            "current": "0.2.0", "available": false, "latest": null, "guidance": null,
            "command": null, "automatic": true, "automatic_allowed": true,
            "checked_at_ms": null, "error": null,
        });
        for (key, value) in change.as_object().unwrap() {
            v[key] = value.clone();
        }
        describe(&v, UNIX_EPOCH + Duration::from_millis(NOW))
    }

    #[test]
    fn test_describes_every_case() {
        let page = "https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v0.3.0";
        let new = said(json!({
            "available": true, "latest": { "version": "0.3.0", "page": page },
            "guidance": "Download it.", "command": "sudo apt install ./it.deb",
            "checked_at_ms": NOW - 3 * 3_600_000,
        }));
        for part in [
            "Audio Ninja 0.3.0 is out. The daemon has 0.2.0.",
            "Download it.",
            "\n    sudo apt install ./it.deb\n",
            page,
            "3 hours ago",
        ] {
            assert!(new.contains(part), "no {part:?} in {new}");
        }

        let same = json!({ "latest": { "version": "0.2.0" }, "checked_at_ms": NOW });
        assert!(said(same).starts_with("Audio Ninja 0.2.0 is up to date.\n"));
        let none = said(json!({ "checked_at_ms": NOW - 60_000 }));
        assert!(none.starts_with("There is no release"), "{none}");
        assert!(none.contains("1 minute ago"), "{none}");
        assert!(said(json!({})).starts_with("Not known yet"));
        assert!(said(json!({ "error": "offline" })).contains("didn't work: offline."));

        assert!(said(json!({ "automatic": false })).contains("updates on"));
        let refused = json!({ "automatic": false, "automatic_allowed": false });
        assert!(said(refused).contains("--no-update-check"));
    }
}
