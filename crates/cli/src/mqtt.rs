// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja mqtt`: show Audio Ninja in Home Assistant, through an MQTT
//! broker.

use std::io::{BufRead, IsTerminal, Write};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum MqttCommands {
    /// Show the broker and whether the daemon is connected to it
    Status {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Connect to the MQTT broker that Home Assistant uses
    Connect {
        /// The broker, HOST or HOST:PORT [default port: 1883]
        broker: String,
        /// User name at the broker. The password is asked for, or read from
        /// standard input when that is not a terminal
        #[arg(long, short)]
        username: Option<String>,
        /// What the topics start with [default: audio-ninja]. Two daemons on
        /// one broker need different ones
        #[arg(long, value_name = "TOPIC")]
        base_topic: Option<String>,
        /// Home Assistant's discovery prefix [default: homeassistant]
        #[arg(long, value_name = "PREFIX")]
        discovery_prefix: Option<String>,
    },
    /// Disconnect, and take Audio Ninja out of Home Assistant
    Off,
}

/// Read a line without showing it.
fn hidden_line(prompt: &str) -> Result<String> {
    use crossterm::event::{read, Event, KeyCode, KeyEventKind, KeyModifiers};
    use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

    eprint!("{prompt}");
    std::io::stderr().flush()?;
    enable_raw_mode()?;
    let mut line = String::new();
    let result = loop {
        let key = match read() {
            Ok(Event::Key(k)) if k.kind != KeyEventKind::Release => k,
            Ok(_) => continue,
            Err(e) => break Err(e.into()),
        };
        match key.code {
            KeyCode::Enter => break Ok(line),
            KeyCode::Char('c' | 'd') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                break Err(anyhow::anyhow!("cancelled"));
            }
            KeyCode::Char(c) => line.push(c),
            KeyCode::Backspace => {
                line.pop();
            }
            _ => {}
        }
    };
    disable_raw_mode()?;
    eprintln!();
    result
}

/// Ask for a line without showing it, or read it from what isn't a terminal.
pub(crate) fn secret_line(prompt: &str) -> Result<String> {
    if std::io::stdin().is_terminal() {
        return hidden_line(prompt);
    }
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .context("could not read it from standard input")?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

/// The connection in a few words.
fn describe(v: &Value) -> String {
    let broker = v["broker"].as_str().unwrap_or("?");
    match v["state"].as_str() {
        Some("connected") => format!("Connected to {broker}"),
        Some("connecting") => match v["last_error"].as_str() {
            Some(e) => format!("Not connected to {broker}: {e}. The daemon keeps trying"),
            None => format!("Connecting to {broker}"),
        },
        _ => "Off: `audio-ninja mqtt connect <broker>` shows Audio Ninja in Home Assistant".into(),
    }
}

pub async fn run(client: &ApiClient, cmd: MqttCommands) -> Result<()> {
    match cmd {
        MqttCommands::Status { json } => {
            let v = client.get("/mqtt").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
                return Ok(());
            }
            println!("{}", describe(&v));
            if v["broker"].is_string() {
                println!(
                    "User name:        {}",
                    v["username"].as_str().unwrap_or("-")
                );
                println!(
                    "Base topic:       {}",
                    v["base_topic"].as_str().unwrap_or("?")
                );
                println!(
                    "Discovery prefix: {}",
                    v["discovery_prefix"].as_str().unwrap_or("?")
                );
            }
        }
        MqttCommands::Connect {
            broker,
            username,
            base_topic,
            discovery_prefix,
        } => {
            if broker.trim().is_empty() {
                bail!("give the broker's name or address; `audio-ninja mqtt off` turns it off");
            }
            let password = match &username {
                Some(user) => {
                    secret_line(&format!("Password of {user} at the broker (not shown): "))?
                }
                None => String::new(),
            };
            let mut body = json!({
                "broker": broker,
                "username": username.unwrap_or_default(),
                "password": password,
            });
            if let Some(t) = base_topic {
                body["base_topic"] = json!(t);
            }
            if let Some(p) = discovery_prefix {
                body["discovery_prefix"] = json!(p);
            }
            let mut v = client.post("/mqtt", Some(body)).await?;
            // Long enough to hear of a wrong password.
            for _ in 0..60 {
                if v["state"] != "connecting" || v["last_error"].is_string() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
                v = client.get("/mqtt").await?;
            }
            println!("{}", describe(&v));
            if v["state"] == "connected" {
                println!(
                    "Home Assistant shows it under Settings > Devices & services > MQTT, \
                     as \"Audio Ninja\"."
                );
            }
        }
        MqttCommands::Off => {
            client.post("/mqtt", Some(json!({ "broker": "" }))).await?;
            println!("Off. Audio Ninja is no longer in Home Assistant.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_describes_the_connection() {
        let d = |state: &str, e: Option<&str>| {
            describe(&json!({ "state": state, "broker": "ha.local", "last_error": e }))
        };
        assert_eq!(d("connected", None), "Connected to ha.local");
        assert_eq!(d("connecting", None), "Connecting to ha.local");
        assert!(d("connecting", Some("no such host")).contains("ha.local: no such host"));
        assert!(d("off", None).starts_with("Off"));
    }
}
