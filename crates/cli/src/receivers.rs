// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja receivers`: let phones and apps play to Audio Ninja.

use anyhow::Result;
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
        /// Receiver: `dlna` or `airplay`
        receiver: String,
        /// Name the apps show
        #[arg(long)]
        name: Option<String>,
        /// Port it listens on
        #[arg(long)]
        port: Option<u16>,
    },
    /// Turn a receiver off
    Disable {
        /// Receiver: `dlna` or `airplay`
        receiver: String,
    },
    /// What happens when a sender starts while something is playing
    Policy { policy: Policy },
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
    for k in ["last_error", "warning"] {
        if let Some(e) = r[k].as_str() {
            s.push_str(&format!(" ({e})"));
        }
    }
    s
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
        } => {
            let mut body = json!({ "enabled": true });
            if let Some(n) = name {
                body["name"] = json!(n);
            }
            if let Some(p) = port {
                body["port"] = json!(p);
            }
            let r = client
                .post(&format!("/receivers/{receiver}"), Some(body))
                .await?;
            println!(
                "{} is on. Apps on your network show it as \"{}\" (port {}).",
                r["label"].as_str().unwrap_or("The receiver"),
                r["name"].as_str().unwrap_or("?"),
                r["port"]
            );
            println!(
                "Any device on the local network can play to it, without a password. \
                 The API stays as it was."
            );
            if let Some(w) = r["warning"].as_str() {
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
    }

    #[test]
    fn test_policy_names() {
        assert_eq!(Policy::LastWins.api_name(), "last_wins");
        assert_eq!(Policy::KeepPlaying.api_name(), "keep_playing");
    }
}
