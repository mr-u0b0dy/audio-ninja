// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja positions …`: where the speakers stand, worked
//! out from a calibration, one distance measured by tape and two more places
//! for the microphone.

use anyhow::{bail, Result};
use clap::{Subcommand, ValueEnum};
use serde_json::{json, Value};

use crate::calibrate::{failure, follow};
use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub(crate) enum PositionCommands {
    /// Show what is known about where each speaker stands
    Show {
        /// Print the daemon's JSON instead of a table
        #[arg(long)]
        json: bool,
    },

    /// Give the distance of one speaker, measured with a tape from the
    /// microphone at your seat; the others follow from it
    Distance {
        /// Speaker id
        speaker: String,
        /// Metres to its front
        metres: f64,
    },

    /// Measure with the microphone at another place. Directions need two:
    /// right and front
    Measure {
        /// Where the microphone is, for somebody at the seat who looks to
        /// the front
        #[arg(value_enum)]
        place: Place,
        /// How far from the seat it is, in metres, 0.3–1 (default 0.5)
        #[arg(long)]
        step: Option<f64>,
        /// Sweep level in dBFS (default: as in the calibration)
        #[arg(long, allow_hyphen_values = true)]
        level_db: Option<f64>,
    },

    /// Move the speakers in the layout to where they were found
    Apply {
        /// Only these speakers, comma separated (default: all that were
        /// found)
        #[arg(long, value_delimiter = ',')]
        speakers: Vec<String>,
        /// Keep the directions of the layout, and use only the distances
        #[arg(long)]
        distances_only: bool,
    },

    /// Move them back to where they were before `apply`
    Undo,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Place {
    /// Your listening seat; only after a calibration on several outputs
    Seat,
    /// To the right of the seat
    Right,
    /// In front of the seat
    Front,
    /// To the left of the seat, in place of right
    Left,
    /// Behind the seat, in place of front
    Back,
}

impl Place {
    fn name(self) -> &'static str {
        match self {
            Self::Seat => "seat",
            Self::Right => "right",
            Self::Front => "front",
            Self::Left => "left",
            Self::Back => "back",
        }
    }
}

pub(crate) async fn run(client: &ApiClient, cmd: PositionCommands) -> Result<()> {
    match cmd {
        PositionCommands::Show { json } => {
            let found = client.get("/placement").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&found)?);
            } else {
                print!("{}", describe(&found));
            }
        }
        PositionCommands::Distance { speaker, metres } => {
            let known = json!({ "speaker_id": speaker, "distance_m": metres });
            let found = client.post("/placement/known", Some(known)).await?;
            print!("{}", describe(&found));
        }
        PositionCommands::Measure {
            place,
            step,
            level_db,
        } => {
            let mut body = json!({ "place": place.name() });
            if let Some(m) = step {
                body["step_m"] = json!(m);
            }
            if let Some(db) = level_db {
                body["level_db"] = json!(db);
            }
            client.post("/placement/measure", Some(body)).await?;
            eprintln!("Measuring. Keep the room quiet, and don't stand in the way.");
            let found = follow(client, "/placement", "/run", "/placement/cancel").await?;
            match found["run"]["state"].as_str() {
                Some("done") => print!("{}", describe(&found)),
                Some("cancelled") => bail!("the measurement was cancelled"),
                _ => bail!("the measurement failed: {}", failure(&found["run"])),
            }
        }
        PositionCommands::Apply {
            speakers,
            distances_only,
        } => {
            let speakers = if speakers.is_empty() {
                let found = client.get("/placement").await?;
                rows(&found)
                    .filter(|s| !s["distance_m"].is_null() || !s["azimuth"].is_null())
                    .filter_map(|s| s["speaker_id"].as_str().map(String::from))
                    .collect()
            } else {
                speakers
            };
            let body = json!({ "speakers": speakers, "directions": !distances_only });
            client.post("/placement/apply", Some(body)).await?;
            println!("The layout has the new places. To go back: audio-ninja positions undo");
        }
        PositionCommands::Undo => {
            client.post("/placement/undo", None).await?;
            println!("The speakers are back where they were");
        }
    }
    Ok(())
}

fn rows(found: &Value) -> impl Iterator<Item = &Value> {
    found["speakers"].as_array().into_iter().flatten()
}

/// What was found, as a table, and what to do next.
fn describe(found: &Value) -> String {
    if rows(found).next().is_none() {
        return "Calibrate first: `audio-ninja calibration start`.\n".into();
    }
    let mut out = format!(
        "{:<8} {:>8}  {:<12} {}\n",
        "Speaker", "Distance", "Direction", "Problem"
    );
    for s in rows(found) {
        let distance = s["distance_m"]
            .as_f64()
            .map_or("–".into(), |m| format!("{m:.2} m"));
        let direction = match (s["azimuth"].as_f64(), s["azimuth_within"].as_f64()) {
            (Some(a), Some(within)) => format!("{a:.0}° ±{within:.0}°"),
            _ => "–".into(),
        };
        let line = format!(
            "{:<8} {distance:>8}  {direction:<12} {}",
            s["speaker_id"].as_str().unwrap_or("?"),
            s["problem"].as_str().unwrap_or("")
        );
        out.push_str(line.trim_end());
        out.push('\n');
    }
    for note in found["notes"].as_array().into_iter().flatten() {
        out.push_str(&format!("Note: {}\n", note.as_str().unwrap_or("")));
    }
    for warning in found["run"]["warnings"].as_array().into_iter().flatten() {
        out.push_str(&format!("Warning: {}\n", warning.as_str().unwrap_or("")));
    }
    if let Some(problem) = found["problem"].as_str() {
        out.push_str(&format!("No directions: {problem}\n"));
    }

    let measured = |place: &str| {
        let places = found["places"].as_array();
        places.is_some_and(|p| p.iter().any(|x| x == place))
    };
    let compared = found["compared"].as_array().map_or(0, Vec::len);
    let mut next = Vec::new();
    if compared > 0 && !measured("seat") {
        next.push("measure seat");
    }
    if compared > 0 && found["known"].is_null() {
        next.push("distance SPEAKER METRES");
    }
    if compared > 1 {
        if !measured("right") && !measured("left") {
            next.push("measure right");
        }
        if !measured("front") && !measured("back") {
            next.push("measure front");
        }
    }
    if !next.is_empty() {
        out.push_str("Next, after `audio-ninja positions`:\n");
        for step in next {
            out.push_str(&format!("  {step}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_describe_what_was_found_and_what_is_left() {
        let mut found = json!({
            "run": { "warnings": [] }, "output": "null:8", "compared": ["FL", "FR"],
            "places": ["seat", "right"], "known": null, "problem": null, "notes": [],
            "speakers": [
                { "speaker_id": "FL", "distance_m": null, "azimuth": null,
                  "azimuth_within": null, "problem": null },
                { "speaker_id": "LFE", "distance_m": null, "azimuth": null,
                  "azimuth_within": null, "problem": "a subwoofer's sound is too low to time" },
            ],
        });
        assert_eq!(
            describe(&found),
            "Speaker  Distance  Direction    Problem\n\
             FL              –  –\n\
             LFE             –  –            a subwoofer's sound is too low to time\n\
             Next, after `audio-ninja positions`:\n  \
               distance SPEAKER METRES\n  measure front\n"
        );
        found["known"] = json!({ "speaker_id": "FL", "distance_m": 1.72 });
        found["places"] = json!(["seat", "left", "front"]);
        found["speakers"][0]["distance_m"] = json!(1.72);
        found["speakers"][0]["azimuth"] = json!(-37.0);
        found["speakers"][0]["azimuth_within"] = json!(3.0);
        let text = describe(&found);
        assert!(text.contains("FL         1.72 m  -37° ±3°\n"), "{text}");
        assert!(!text.contains("Next"), "{text}");
        assert!(describe(&json!({ "speakers": [] })).contains("Calibrate first"));
    }
}
