// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja receivers`: let phones, apps and music servers play to Audio
//! Ninja.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Subcommand, ValueEnum};
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Policy {
    /// A new sender takes over from whatever is playing
    LastWins,
    /// A new sender is refused while something is playing
    KeepPlaying,
}

impl Policy {
    fn api_name(self) -> &'static str {
        match self {
            Policy::LastWins => "last_wins",
            Policy::KeepPlaying => "keep_playing",
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum ReceiverCommands {
    /// List the receivers and who is sending
    List {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Turn a receiver on: apps on the local network can then play to it
    Enable {
        /// Receiver: `dlna`, `airplay`, `snapcast` or `sendspin` (Music
        /// Assistant)
        receiver: String,
        /// Name the apps show
        #[arg(long)]
        name: Option<String>,
        /// Port it listens on; for `snapcast`, the server's port
        #[arg(long)]
        port: Option<u16>,
        /// For `snapcast`: the server to play from, HOST or HOST:PORT
        /// [default: the first one found on the network]. "" looks for one
        /// again
        #[arg(long)]
        server: Option<String>,
    },
    /// Turn a receiver off
    Disable {
        /// Receiver: `dlna`, `airplay`, `snapcast` or `sendspin`
        receiver: String,
    },
    /// What happens when a sender starts while something is playing
    Policy { policy: Policy },
    /// Pair a Sendspin server, such as Music Assistant, with this player
    ///
    /// Start pairing in the server and choose the code; it is shown here.
    /// What servers play is silent meanwhile.
    Pair {
        /// Print the pairing token instead, for servers that take one.
        /// Whoever has it can pair at any time
        #[arg(long)]
        show_token: bool,
    },
    /// Let only paired Sendspin servers play, or any on the network again
    OnlyPaired { only: OnOff },
    /// Forget a paired Sendspin server
    Forget {
        /// The server: its name, or the start of its id
        server: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

/// The receiver that pairs.
const PAIRS: &str = "/receivers/sendspin";

/// Accept pairing, and show the code until it is done.
async fn pair(client: &ApiClient) -> Result<()> {
    let path = format!("{PAIRS}/pairing");
    client.post(&path, Some(json!({ "open": true }))).await?;
    println!(
        "Now add this player in your music server (Music Assistant: Settings, Players) and \
         choose to pair with a code."
    );
    let mut shown = (None, 0);
    loop {
        let r = client.get(PAIRS).await?;
        let p = &r["pairing"];
        if let Some(server) = p["just_paired"].as_str() {
            println!("Paired with {server}.");
            if p["unpaired_access"] == true {
                println!(
                    "Other servers can still play without pairing. To let only paired ones play:\n  \
                     audio-ninja receivers only-paired on"
                );
            }
            return Ok(());
        }
        let code = p["code"].as_str().map(str::to_string);
        if code.is_none() && p["open"] != true {
            bail!("not paired: the time is over, or it was cancelled");
        }
        let now = (code, p["wrong_codes"].as_u64().unwrap_or(0));
        if now != shown {
            match &now {
                (Some(code), 0) => println!("Code: {}", grouped(code)),
                (Some(code), _) => println!("That was a wrong code. It is {}", grouped(code)),
                (None, _) => {}
            }
            shown = now;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// A code as people read it: 123-456.
fn grouped(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((a, b)) if !b.is_empty() => format!("{a}-{b}"),
        _ => code.to_string(),
    }
}

/// A receiver's state in a few words.
fn state_label(r: &Value) -> String {
    let mut s = match r["state"].as_str().unwrap_or("?") {
        "off" => "off".to_string(),
        "waiting" => "on, nobody is sending".to_string(),
        "active" => "playing".to_string(),
        "error" => "not running".to_string(),
        other => other.to_string(),
    };
    if let Some(to) = r["connected_to"].as_str() {
        s.push_str(&format!(", connected to {to}"));
    }
    for k in ["last_error", "warning"] {
        if let Some(e) = r[k].as_str() {
            s.push_str(&format!(" ({e})"));
        }
    }
    s
}

/// What to say once a receiver is on.
fn on_message(r: &Value) -> String {
    let label = r["label"].as_str().unwrap_or("The receiver");
    let name = r["name"].as_str().unwrap_or("?");
    if r["id"] == "snapcast" {
        let from = match r["server"].as_str() {
            Some(s) => format!("the server at {s}"),
            None => "the first Snapcast server found on your network".to_string(),
        };
        return format!(
            "{label} is on. It plays what {from} sends, and is called \"{name}\" there.\n\
             `audio-ninja receivers list` shows whether it is connected."
        );
    }
    if r["pairing"]["unpaired_access"] == false {
        return format!(
            "{label} is on. Servers on your network show it as \"{name}\" (port {}).\n\
             Only paired ones can play to it: `audio-ninja receivers pair` pairs one.",
            r["port"]
        );
    }
    format!(
        "{label} is on. Apps on your network show it as \"{name}\" (port {}).\n\
         Any device on the local network can play to it, without a password. \
         The API stays as it was.",
        r["port"]
    )
}

fn print_list(v: &Value) {
    println!("{:<10} {:<24} {:>6}  state", "receiver", "name", "port");
    for r in v["receivers"].as_array().into_iter().flatten() {
        println!(
            "{:<10} {:<24} {:>6}  {}",
            r["id"].as_str().unwrap_or("?"),
            r["name"].as_str().unwrap_or("?"),
            r["port"].as_u64().unwrap_or(0),
            state_label(r)
        );
    }
    if let Some(a) = v["active"].as_object() {
        println!(
            "\nPlaying from {}: {}",
            a["sender"]["address"].as_str().unwrap_or("?"),
            a["track"]["title"].as_str().unwrap_or("untitled")
        );
    }
    println!(
        "\nWhen a sender starts while something plays: {}",
        match v["policy"].as_str() {
            Some("keep_playing") => "it is refused (keep-playing)",
            _ => "it takes over (last-wins)",
        }
    );
}

pub async fn receivers(client: &ApiClient, cmd: ReceiverCommands) -> Result<()> {
    match cmd {
        ReceiverCommands::List { json } => {
            let v = client.get("/receivers").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                print_list(&v);
            }
        }
        ReceiverCommands::Enable {
            receiver,
            name,
            port,
            server,
        } => {
            let mut body = json!({ "enabled": true });
            if let Some(n) = name {
                body["name"] = json!(n);
            }
            if let Some(p) = port {
                body["port"] = json!(p);
            }
            if let Some(s) = server {
                body["server"] = json!(s);
            }
            let r = client
                .post(&format!("/receivers/{receiver}"), Some(body))
                .await?;
            println!("{}", on_message(&r));
            // Just turned on, a Snapcast client is still connecting.
            if let Some(w) = r["warning"].as_str().filter(|_| r["id"] != "snapcast") {
                println!("Warning: {w}");
            }
        }
        ReceiverCommands::Disable { receiver } => {
            let r = client
                .post(
                    &format!("/receivers/{receiver}"),
                    Some(json!({ "enabled": false })),
                )
                .await?;
            println!("{} is off.", r["label"].as_str().unwrap_or("The receiver"));
        }
        ReceiverCommands::Pair { show_token: true } => {
            let v = client.get(&format!("{PAIRS}/pairing/token")).await?;
            println!("{}", v["token"].as_str().context("no token")?);
        }
        ReceiverCommands::Pair { .. } => pair(client).await?,
        ReceiverCommands::OnlyPaired { only } => {
            let only = only == OnOff::On;
            let body = json!({ "unpaired_access": !only });
            let r = client.post(&format!("{PAIRS}/pairing"), Some(body)).await?;
            let paired = r["pairing"]["servers"].as_array().map_or(0, Vec::len);
            println!(
                "{}",
                match (only, paired) {
                    (false, _) => "Any Sendspin server on the local network can play.",
                    (true, 0) =>
                        "Only paired Sendspin servers can play. None is paired yet: \
                         `audio-ninja receivers pair` pairs one.",
                    (true, _) => "Only paired Sendspin servers can play.",
                }
            );
        }
        ReceiverCommands::Forget { server } => {
            let r = client.get(PAIRS).await?;
            let s = crate::sendspin::find(&r["pairing"]["servers"], &server)?;
            let id = s["id"].as_str().context("a server without id")?;
            client.delete(&format!("{PAIRS}/pairing/{id}")).await?;
            println!("{} is forgotten.", s["name"].as_str().unwrap_or("It"));
        }
        ReceiverCommands::Policy { policy } => {
            client
                .post("/receivers", Some(json!({ "policy": policy.api_name() })))
                .await?;
            println!(
                "{}",
                match policy {
                    Policy::LastWins => "A new sender takes over from whatever is playing.",
                    Policy::KeepPlaying => "A new sender is refused while something is playing.",
                }
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_state_labels() {
        let label = |v: Value| state_label(&v);
        assert_eq!(label(json!({"state": "off"})), "off");
        assert_eq!(
            label(json!({"state": "error", "last_error": "port taken"})),
            "not running (port taken)"
        );
        assert_eq!(
            label(json!({"state": "waiting", "warning": "not announced"})),
            "on, nobody is sending (not announced)"
        );
        assert_eq!(
            label(json!({"state": "active", "connected_to": "192.168.1.5:1704"})),
            "playing, connected to 192.168.1.5:1704"
        );
    }

    #[test]
    fn test_what_turning_on_says() {
        let r = json!({"id": "sendspin", "label": "Sendspin", "name": "Den", "port": 8928});
        assert!(on_message(&r).contains("show it as \"Den\" (port 8928)"));
        assert!(on_message(&r).contains("without a password"));
        let mut r = r;
        r["pairing"] = json!({ "unpaired_access": false });
        assert!(on_message(&r).contains("Only paired ones"));
        assert_eq!(grouped("123456"), "123-456");
        assert_eq!(grouped(""), "");
        let r = json!({"id": "snapcast", "label": "Snapcast", "name": "Den", "port": 1704});
        assert!(on_message(&r).contains("first Snapcast server found"));
        let mut r = r;
        r["server"] = json!("music.local");
        assert!(on_message(&r).contains("the server at music.local"));
    }

    #[test]
    fn test_policy_names() {
        assert_eq!(Policy::LastWins.api_name(), "last_wins");
        assert_eq!(Policy::KeepPlaying.api_name(), "keep_playing");
    }
}
