// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja auracast`: broadcast to many Auracast devices at once.

use std::time::Duration;

use anyhow::{bail, Result};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::{json, Value};

use crate::mqtt::secret_line;
use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum AuracastCommands {
    /// Show whether the broadcast is on the air
    Status {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Broadcast, with the settings of last time unless you give others
    ///
    /// The computer's own sound stops for a moment, and its Bluetooth too if it
    /// already broadcasts.
    On(Settings),
    /// End the broadcast. The computer's own sound and Bluetooth stop for a
    /// moment
    Off,
}

#[derive(Args, Debug)]
pub struct Settings {
    /// What speakers, earbuds and phones list it as, 4 to 32 characters
    #[arg(long)]
    name: Option<String>,
    /// Ask for a code that listeners have to enter, or read it from standard
    /// input when that is not a terminal: 4 to 16 letters without accents,
    /// digits or signs
    #[arg(long, conflicts_with = "no_code")]
    code: bool,
    /// Let anyone near listen
    #[arg(long)]
    no_code: bool,
    /// `high` for most speakers and earbuds, `standard` for hearing aids too
    #[arg(long, value_enum)]
    quality: Option<Quality>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Quality {
    High,
    Standard,
}

fn describe(v: &Value) -> Vec<String> {
    if let Some(why) = v["unavailable"].as_str() {
        return vec![why.into()];
    }
    let name = v["name"].as_str().unwrap_or("?");
    let code = match v["code_set"].as_bool() {
        Some(true) => "Listeners need the code.",
        _ => "Anyone near can listen.",
    };
    match v["state"].as_str() {
        Some("on_air") => vec![
            format!("On the air as {name:?}. {code}"),
            "To hear music on it, make bluetooth:auracast a stereo zone.".into(),
        ],
        Some("starting") => vec![format!("Starting as {name:?}. {code}")],
        Some("problem") => vec![
            format!("Not on the air. {}", v["problem"].as_str().unwrap_or("")),
            "The daemon keeps trying.".into(),
        ],
        _ => vec!["Off: `audio-ninja auracast on` starts it".into()],
    }
}

fn show(v: &Value) {
    for line in describe(v) {
        println!("{line}");
    }
}

pub async fn run(client: &ApiClient, cmd: AuracastCommands) -> Result<()> {
    match cmd {
        AuracastCommands::Status { json } => {
            let v = client.get("/auracast").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                show(&v);
            }
        }
        AuracastCommands::On(settings) => {
            let mut v = client.get("/auracast").await?;
            if let Some(why) = v["unavailable"].as_str() {
                bail!("{why}");
            }
            let mut body = json!({ "enabled": true });
            if let Some(name) = settings.name {
                body["name"] = json!(name);
            }
            if settings.code {
                body["code"] = json!(secret_line("Code for listeners (not shown): ")?);
            } else if settings.no_code {
                body["code"] = json!("");
            }
            if let Some(quality) = settings.quality {
                body["quality"] = json!(match quality {
                    Quality::High => "high",
                    Quality::Standard => "standard",
                });
            }
            v = client.post("/auracast", Some(body)).await?;
            // The sound system starts again first.
            for _ in 0..150 {
                if v["state"] != "starting" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
                v = client.get("/auracast").await?;
            }
            show(&v);
        }
        AuracastCommands::Off => {
            let off = json!({ "enabled": false });
            client.post("/auracast", Some(off)).await?;
            println!("Off.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_says_how_it_goes() {
        let first = |v: Value| describe(&v).remove(0);
        let on = json!({ "state": "on_air", "name": "Patio", "code_set": true });
        assert_eq!(
            first(on),
            "On the air as \"Patio\". Listeners need the code."
        );
        let off = json!({ "state": "off", "unavailable": null });
        assert!(first(off).starts_with("Off"));
        let problem = json!({ "state": "problem", "problem": "Bluetooth is off." });
        assert_eq!(first(problem), "Not on the air. Bluetooth is off.");
        let mac = json!({ "state": "off", "unavailable": "Only Linux." });
        assert_eq!(first(mac), "Only Linux.");
    }
}
