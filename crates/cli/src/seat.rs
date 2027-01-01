// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja seat`: where you sit, and seats to come back to.

use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum SeatCommands {
    /// Show where the sound is centred, the saved seats, and what changes at
    /// this one
    Show {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Centre the sound on a place, in metres from the main seat
    ///
    /// The main seat is where the distances of your layout start, and where
    /// the microphone stood for the calibration.
    Here {
        /// To the right; negative to the left, e.g. -1.2
        #[arg(allow_hyphen_values = true)]
        right: f32,
        /// Towards the front; negative to the back
        #[arg(allow_hyphen_values = true, default_value_t = 0.0)]
        front: f32,
    },
    /// Centre the sound on a saved seat, or on `main`
    Use {
        /// Its name or id
        seat: String,
    },
    /// Save the place where the sound is centred now
    Save { name: String },
    /// Remove a saved seat; the sound stays where it is
    Remove {
        /// Its name or id
        seat: String,
    },
}

/// The id of the seat that `name` means.
fn find(view: &Value, name: &str) -> Result<String> {
    if name.eq_ignore_ascii_case("main") {
        return Ok("main".into());
    }
    let saved = view["saved"].as_array().cloned().unwrap_or_default();
    let called = |key: &str| {
        saved.iter().find(|s| {
            s[key]
                .as_str()
                .is_some_and(|n| n.to_lowercase() == name.trim().to_lowercase())
        })
    };
    let Some(seat) = called("name").or_else(|| called("id")) else {
        let names: Vec<&str> = saved.iter().filter_map(|s| s["name"].as_str()).collect();
        if names.is_empty() {
            bail!("no seat is saved in this layout; save one with `audio-ninja seat save NAME`");
        }
        bail!("there is no seat {name:?}; there are {}", names.join(", "));
    };
    seat["id"]
        .as_str()
        .map(Into::into)
        .ok_or_else(|| anyhow!("the daemon gave a seat without an id"))
}

/// `1.20 m left, 0.30 m ahead`.
fn place(seat: &Value) -> String {
    let side = |key: &str, more: &str, less: &str| {
        let x = seat[key].as_f64().unwrap_or(0.0);
        let way = if x < 0.0 { less } else { more };
        (x != 0.0).then(|| format!("{:.2} m {way}", x.abs()))
    };
    let parts: Vec<String> = [
        side("right_m", "right", "left"),
        side("front_m", "ahead", "back"),
    ]
    .into_iter()
    .flatten()
    .collect();
    parts.join(", ")
}

fn describe(v: &Value) -> Vec<String> {
    if v["available"] == false {
        return vec!["No layout is set; seats are places between its speakers.".into()];
    }
    let mut lines = Vec::new();
    let id = v["current"]["id"].as_str();
    let saved = v["saved"].as_array().cloned().unwrap_or_default();
    lines.push(match id {
        Some("main") => "The sound is centred on the main seat.".into(),
        _ => {
            let name = saved.iter().find(|s| s["id"].as_str() == id);
            let name = name.and_then(|s| s["name"].as_str());
            let place = place(&v["current"]);
            match name {
                Some(name) => format!("The sound is centred on {name} ({place})."),
                None => format!("The sound is centred {place} of the main seat."),
            }
        }
    });
    if v["distances_set"] == false {
        lines.push(
            "Your layout still has every speaker 1 m away. Set the real distances first, or \
             measure them."
                .into(),
        );
    }
    let speakers = v["speakers"].as_array().cloned().unwrap_or_default();
    if !speakers.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "{:<12} {:>9} {:>9} {:>9}",
            "speaker", "distance", "delay", "level"
        ));
        for s in &speakers {
            lines.push(format!(
                "{:<12} {:>7.2} m {:>6.2} ms {:>6.1} dB",
                s["speaker_id"].as_str().unwrap_or("?"),
                s["distance_m"].as_f64().unwrap_or(0.0),
                s["delay_ms"].as_f64().unwrap_or(0.0),
                s["gain_db"].as_f64().unwrap_or(0.0),
            ));
        }
        lines.push("On top of each speaker's own delay and level.".into());
    }
    if !saved.is_empty() {
        lines.push(String::new());
        lines.push("Saved seats:".into());
        for s in &saved {
            let here = if s["id"].as_str() == id { "*" } else { " " };
            lines.push(format!(
                "{here} {:<20} {}",
                s["name"].as_str().unwrap_or("?"),
                place(s)
            ));
        }
    }
    lines
}

pub async fn seat(client: &ApiClient, cmd: SeatCommands) -> Result<()> {
    let shown = match cmd {
        SeatCommands::Show { json } => {
            let v = client.get("/seats").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
                return Ok(());
            }
            v
        }
        SeatCommands::Here { right, front } => {
            let body = json!({ "right_m": right, "front_m": front });
            client.post("/seats/current", Some(body)).await?
        }
        SeatCommands::Use { seat } => {
            let id = find(&client.get("/seats").await?, &seat)?;
            client
                .post("/seats/current", Some(json!({ "id": id })))
                .await?
        }
        SeatCommands::Save { name } => client.post("/seats", Some(json!({ "name": name }))).await?,
        SeatCommands::Remove { seat } => {
            let id = find(&client.get("/seats").await?, &seat)?;
            if id == "main" {
                bail!("the main seat is always there");
            }
            client.delete(&format!("/seats/{id}")).await?;
            println!("Removed {seat}.");
            return Ok(());
        }
    };
    for line in describe(&shown) {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Value {
        json!({
            "available": true, "distances_set": true,
            "current": { "right_m": -1.2, "front_m": 0.3, "id": "armchair" },
            "saved": [
                { "id": "armchair", "name": "Armchair", "right_m": -1.2, "front_m": 0.3 },
                { "id": "seat", "name": "कुर्सी", "right_m": 0.0, "front_m": -1.0 }],
            "speakers": [
                { "speaker_id": "FL", "distance_m": 1.85, "delay_ms": 3.61, "gain_db": -4.2 }],
        })
    }

    #[test]
    fn test_seats_are_found_by_name_or_id() {
        let v = view();
        assert_eq!(find(&v, "armchair").unwrap(), "armchair");
        assert_eq!(find(&v, " ARMCHAIR").unwrap(), "armchair");
        assert_eq!(find(&v, "कुर्सी").unwrap(), "seat");
        assert_eq!(find(&v, "Main").unwrap(), "main");
        let error = find(&v, "stool").unwrap_err().to_string();
        assert!(error.contains("Armchair, कुर्सी"), "{error}");
    }

    #[test]
    fn test_what_is_said_about_a_seat() {
        let text = describe(&view()).join("\n");
        assert!(
            text.contains("centred on Armchair (1.20 m left, 0.30 m ahead)"),
            "{text}"
        );
        assert!(text.contains("3.61 ms"), "{text}");
        assert!(text.contains("कुर्सी"), "{text}");
        assert!(text.contains("1.00 m back"), "{text}");

        let mut v = view();
        v["current"]["id"] = Value::Null;
        v["distances_set"] = json!(false);
        let text = describe(&v).join("\n");
        assert!(text.contains("1.20 m left, 0.30 m ahead of the main seat"));
        assert!(text.contains("1 m away"), "{text}");
        let none = describe(&json!({ "available": false }));
        assert!(none[0].contains("No layout"));
    }
}
