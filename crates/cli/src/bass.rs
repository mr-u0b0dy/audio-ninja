// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja bass`: small speakers, crossovers and the LFE gain.

use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum BassCommands {
    /// Show which speakers are small, their crossovers and the subwoofers
    Show {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Change some settings; the others stay as they are
    ///
    /// A subwoofer's level and delay are its route's: `routing set` takes them
    /// as `,trim=DB,delay=MS`, and calibration fills them in.
    Set {
        /// Speakers whose bass goes to the subwoofers, e.g. `SL,SR`, or `all`
        #[arg(long, value_delimiter = ',')]
        small: Vec<String>,
        /// Speakers that play their own bass, e.g. `FL,FR`, or `all`
        #[arg(long, value_delimiter = ',')]
        large: Vec<String>,
        /// Crossover in Hz, 40 to 250, for the speakers in --small, or
        /// without it for every small speaker
        #[arg(long)]
        crossover: Option<f32>,
        /// Gain of the LFE channel in dB, -20 to 15 (10 is standard; 0 when an
        /// AV receiver adds it)
        #[arg(long, allow_hyphen_values = true)]
        lfe_gain: Option<f32>,
    },
}

/// The ids that `names` means among the speakers in `view`.
fn pick(view: &Value, names: &[String]) -> Vec<String> {
    let all = || view["speakers"].as_array().into_iter().flatten();
    if names.iter().any(|n| n == "all") {
        all()
            .filter_map(|s| s["id"].as_str().map(Into::into))
            .collect()
    } else {
        names.to_vec()
    }
}

/// The `POST /bass` body for a `bass set`.
fn changes(
    view: &Value,
    small: &[String],
    large: &[String],
    crossover: Option<f32>,
    lfe_gain: Option<f32>,
) -> Result<Value> {
    let small_ids = pick(view, small);
    let large_ids: Vec<String> = pick(view, large)
        .into_iter()
        // `--large all --small SL` means all but SL, and the other way round.
        .filter(|id| !(small_ids.contains(id) && large.iter().any(|n| n == "all")))
        .collect();
    let small_ids: Vec<String> = small_ids
        .into_iter()
        .filter(|id| !(large_ids.contains(id) && small.iter().any(|n| n == "all")))
        .collect();
    if let Some(id) = small_ids.iter().find(|id| large_ids.contains(id)) {
        bail!("{id} is in both --small and --large");
    }
    let mut speakers: Vec<Value> = Vec::new();
    for id in &large_ids {
        speakers.push(json!({ "id": id, "size": "large" }));
    }
    for id in &small_ids {
        speakers.push(json!({ "id": id, "size": "small" }));
    }
    if let Some(hz) = crossover {
        if small.is_empty() {
            for s in view["speakers"].as_array().into_iter().flatten() {
                let id = s["id"].as_str().unwrap_or_default();
                if s["size"] == "small" && !large_ids.iter().any(|l| l == id) {
                    speakers.push(json!({ "id": id, "crossover_hz": hz }));
                }
            }
            if speakers.iter().all(|s| s.get("crossover_hz").is_none()) {
                bail!("no speaker is small; name some with --small");
            }
        } else {
            for s in speakers.iter_mut().filter(|s| s["size"] == "small") {
                s["crossover_hz"] = json!(hz);
            }
        }
    }
    let mut body = json!({});
    if !speakers.is_empty() {
        body["speakers"] = json!(speakers);
    }
    if let Some(gain) = lfe_gain {
        body["lfe_gain_db"] = json!(gain);
    }
    if body == json!({}) {
        bail!("nothing to change: give --small, --large, --crossover or --lfe-gain");
    }
    Ok(body)
}

fn print_view(v: &Value) {
    println!("LFE gain: {} dB", v["lfe_gain_db"]);
    let list = |key: &str| v[key].as_array().cloned().unwrap_or_default();
    let speakers = list("speakers");
    if speakers.is_empty() {
        println!("No layout is set; bass management starts with one.");
        return;
    }
    println!("\n{:<12} {:<24} size", "speaker", "name");
    for s in speakers {
        let size = match s["size"].as_str() {
            Some("small") => format!("small, below {} Hz", s["crossover_hz"]),
            _ => "large".into(),
        };
        println!(
            "{:<12} {:<24} {size}",
            s["id"].as_str().unwrap_or("?"),
            s["name"].as_str().unwrap_or("?")
        );
    }
    println!();
    for s in list("subwoofers") {
        let set = match (s["level_db"].as_f64(), s["delay_ms"].as_f64()) {
            (Some(level), Some(delay)) => format!("{level} dB, {delay} ms"),
            _ => "automatic wiring".into(),
        };
        let now = s["levels"]["rms_db"]
            .as_f64()
            .map_or(String::new(), |db| format!(", plays at {db:.1} dBFS"));
        println!("Subwoofer {}: {set}{now}", s["id"].as_str().unwrap_or("?"));
    }
    let on: Vec<String> = list("plays_on")
        .iter()
        .filter_map(|s| s.as_str().map(Into::into))
        .collect();
    if !on.is_empty() {
        println!("The bass plays on {}", on.join(", "));
    }
}

pub async fn bass(client: &ApiClient, cmd: BassCommands) -> Result<()> {
    let view = client.get("/bass").await?;
    match cmd {
        BassCommands::Show { json: true } => println!("{}", serde_json::to_string_pretty(&view)?),
        BassCommands::Show { json: false } => print_view(&view),
        BassCommands::Set {
            small,
            large,
            crossover,
            lfe_gain,
        } => {
            let body = changes(&view, &small, &large, crossover, lfe_gain)?;
            print_view(&client.post("/bass", Some(body)).await?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Value {
        json!({"speakers": [{"id": "FL", "size": "large"}, {"id": "SL", "size": "small"},
                            {"id": "SR", "size": "small"}]})
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn test_changes() {
        let set = |small: &[&str], large: &[&str], hz, gain| {
            changes(&view(), &ids(small), &ids(large), hz, gain)
        };
        assert_eq!(
            set(&["FL"], &[], Some(90.0), None).unwrap(),
            json!({"speakers": [{"id": "FL", "size": "small", "crossover_hz": 90.0}]})
        );
        assert_eq!(
            set(&[], &["SL"], Some(90.0), Some(0.0)).unwrap(),
            json!({"speakers": [{"id": "SL", "size": "large"}, {"id": "SR", "crossover_hz": 90.0}],
                   "lfe_gain_db": 0.0})
        );
        assert_eq!(
            set(&["all"], &["FL"], None, None).unwrap(),
            json!({"speakers": [{"id": "FL", "size": "large"}, {"id": "SL", "size": "small"},
                                {"id": "SR", "size": "small"}]})
        );
        assert!(set(&["FL"], &["FL"], None, None).is_err());
        assert!(set(&[], &["all"], Some(90.0), None).is_err());
        assert!(set(&[], &[], None, None).is_err());
    }
}
