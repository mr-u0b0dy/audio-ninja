// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja anti-noise`: less of a steady low hum at the seat.

use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum AntiNoiseCommands {
    /// Show whether it has found a hum, and how much quieter that is
    Show {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Look for a hum with a microphone at your seat, and play its opposite
    ///
    /// Only while nothing plays. It is off again whenever the daemon starts.
    /// If it is on, it starts afresh.
    On {
        /// The microphone, by an id or name from `input devices`; `default`
        /// for the system's
        #[arg(long)]
        device: Option<String>,
    },
    /// Stop it
    Off,
}

/// How it goes, in a line or two.
fn describe(view: &Value) -> Vec<String> {
    if let Some(why) = view["unavailable"].as_str() {
        return vec![why.into()];
    }
    let status = &view["status"];
    let problem = status["problem"].as_str().unwrap_or_default();
    let tones = status["tones"].as_array().cloned().unwrap_or_default();
    let hz = |t: &Value| format!("{:.1} Hz", t["hz"].as_f64().unwrap_or(0.0));
    let now = match status["state"].as_str() {
        Some("paused") => format!("Paused: {problem}"),
        Some("listening") => "Listening for a steady hum".into(),
        Some("measuring") => {
            let hums: Vec<String> = tones.iter().map(hz).collect();
            format!(
                "Found a hum at {}. Playing it softly to hear how the speakers arrive",
                hums.join(" and ")
            )
        }
        Some("cancelling") => {
            let quieter = |t: &Value| {
                let db = t["quieter_db"].as_f64().unwrap_or(0.0);
                format!("{} {:.0} dB quieter", hz(t), db.max(0.0))
            };
            let hums: Vec<String> = tones.iter().map(quieter).collect();
            format!("At the microphone: {}", hums.join(", "))
        }
        Some("resting") => "Waiting before it tries again".into(),
        Some("gave_up") => {
            "It didn't work three times, so it stays silent. `anti-noise on` tries again".into()
        }
        Some("unavailable") => format!("It can't work now: {problem}"),
        _ => "Off".into(),
    };
    let mut lines = vec![now];
    if let Some(why) = status["stopped"].as_str() {
        lines.push(format!("It stopped last because {why}"));
    }
    lines
}

pub async fn run(client: &ApiClient, command: AntiNoiseCommands) -> Result<()> {
    let view = match command {
        AntiNoiseCommands::Show { json } => {
            let view = client.get("/anti-noise").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&view)?);
                return Ok(());
            }
            view
        }
        AntiNoiseCommands::On { device } => {
            let view = client.get("/anti-noise").await?;
            if let Some(why) = view["unavailable"].as_str() {
                bail!("{why}");
            }
            let mut body = json!({ "enabled": true });
            if let Some(device) = device {
                let default = device == "default";
                body["input_device"] = json!(if default { "" } else { &device });
            }
            client.post("/anti-noise", Some(body)).await?
        }
        AntiNoiseCommands::Off => {
            let off = json!({ "enabled": false });
            client.post("/anti-noise", Some(off)).await?
        }
    };
    for line in describe(&view) {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_says_how_it_goes() {
        let mut view = json!({
            "available": true, "unavailable": null, "enabled": true,
            "status": {
                "state": "cancelling", "problem": null, "stopped": "the room got louder",
                "tones": [{ "hz": 59.96, "quieter_db": 21.6 }, { "hz": 119.9, "quieter_db": -0.4 }],
            },
        });
        assert_eq!(
            describe(&view),
            [
                "At the microphone: 60.0 Hz 22 dB quieter, 119.9 Hz 0 dB quieter",
                "It stopped last because the room got louder"
            ]
        );
        view["status"] = json!({ "state": "paused", "problem": "something plays" });
        assert_eq!(describe(&view), ["Paused: something plays"]);
        view["status"] = json!({ "state": "off" });
        assert_eq!(describe(&view), ["Off"]);
        view["unavailable"] = json!("not in this build");
        assert_eq!(describe(&view), ["not in this build"]);
    }
}
