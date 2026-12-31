// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja room-noise`: playing louder while the room is noisy.

use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum RoomNoiseCommands {
    /// Show the settings, how noisy the room is, and how much louder it plays
    Show {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Listen to the room with a microphone, and play louder while it is noisy
    ///
    /// Turn it on while the room is as quiet as it usually gets: louder noise
    /// than that is what counts. What isn't given stays as it is.
    On {
        /// The microphone, by an id or name from `input devices`; `default`
        /// for the system's
        #[arg(long)]
        device: Option<String>,
        /// What gets louder: everything, or only the voices in it
        #[arg(long, value_parser = ["everything", "voices"])]
        lift: Option<String>,
        /// How much louder it may get, 3 to 12 dB
        #[arg(long)]
        most_db: Option<f32>,
    },
    /// Stop listening
    Off,
}

/// How it is, in a line or two.
fn describe(view: &Value) -> String {
    let status = &view["status"];
    let what = if view["lift"] == "voices" {
        "Voices"
    } else {
        "Everything"
    };
    let settings = format!(
        "{what} up to {} dB louder, by {}",
        view["most_db"],
        view["input_device"]
            .as_str()
            .unwrap_or("the default microphone")
    );
    let now = match status["state"].as_str() {
        Some("waiting") => "Nothing plays, so the microphone is off".into(),
        Some("learning") => "Finding out how the room sounds".into(),
        // Music 12 dB above the noise is easy to hear, and hides how loud that is.
        Some("listening") if status["music_above_noise_db"].as_f64() > Some(12.0) => format!(
            "Noise too quiet to matter; playing {:.1} dB louder",
            status["boost_db"].as_f64().unwrap_or(0.0)
        ),
        Some("listening") => format!(
            "Noise {:.0} dB above the quietest; playing {:.1} dB louder{}",
            status["noise_risen_db"].as_f64().unwrap_or(0.0),
            status["boost_db"].as_f64().unwrap_or(0.0),
            if status["at_full_volume"] == true {
                ", as the volume is all the way up"
            } else {
                ""
            }
        ),
        Some("unavailable") => String::new(),
        _ => return "Off".into(),
    };
    let problem = status["problem"].as_str().unwrap_or_default();
    [settings.as_str(), &now, problem]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub async fn room_noise(client: &ApiClient, command: RoomNoiseCommands) -> Result<()> {
    let body = match command {
        RoomNoiseCommands::Show { json } => {
            let view = client.get("/room-noise").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&view)?);
            } else {
                println!("{}", describe(&view));
            }
            return Ok(());
        }
        RoomNoiseCommands::Off => json!({ "enabled": false }),
        RoomNoiseCommands::On {
            device,
            lift,
            most_db,
        } => {
            if most_db.is_some_and(|db| !(3.0..=12.0).contains(&db)) {
                bail!("--most-db takes 3 to 12");
            }
            let mut body = json!({ "enabled": true });
            if let Some(device) = device {
                let default = device == "default";
                body["input_device"] = json!(if default { "" } else { &device });
            }
            if let Some(lift) = lift {
                body["lift"] = json!(lift);
            }
            if let Some(db) = most_db {
                body["most_db"] = json!(db);
            }
            body
        }
    };
    let view = client.post("/room-noise", Some(body)).await?;
    println!("{}", describe(&view));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_it_is() {
        let mut view = json!({
            "enabled": true, "lift": "everything", "most_db": 6.0,
            "status": {
                "state": "listening", "problem": null, "noise_risen_db": 14.6,
                "boost_db": 4.25, "at_full_volume": false,
            },
        });
        assert_eq!(
            describe(&view),
            "Everything up to 6.0 dB louder, by the default microphone\n\
             Noise 15 dB above the quietest; playing 4.2 dB louder"
        );
        view["status"]["music_above_noise_db"] = json!(20.5);
        assert!(describe(&view).ends_with("\nNoise too quiet to matter; playing 4.2 dB louder"));
        view["status"] = json!({ "state": "unavailable", "problem": "no microphone found" });
        view["input_device"] = json!("USB Mic");
        assert!(describe(&view).ends_with("by USB Mic\nno microphone found"));
        view["status"] = json!({ "state": "off" });
        assert_eq!(describe(&view), "Off");
    }
}
