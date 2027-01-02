// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja tone`: bass, treble and the equalizer.

use anyhow::{bail, Context, Result};
use audio_ninja::tone::{ToneSettings, EQUALIZER_HZ};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum ToneCommands {
    /// Show bass, treble and the equalizer
    Show {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Change some settings and turn the tone controls on; the others stay
    ///
    /// All gains are in dB, from -12 to 12. Room correction stays as it is.
    Set {
        /// Gain of the lowest notes
        #[arg(long, value_name = "DB", allow_hyphen_values = true)]
        bass: Option<f32>,
        /// Gain of the highest notes
        #[arg(long, value_name = "DB", allow_hyphen_values = true)]
        treble: Option<f32>,
        /// Equalizer bands, e.g. `62=3,1k=-2`: 31, 62, 125, 250, 500, 1k, 2k,
        /// 4k, 8k or 16k
        #[arg(long, value_name = "HZ=DB", value_delimiter = ',')]
        band: Vec<String>,
    },
    /// Turn the tone controls on, as they were set
    On,
    /// Turn the tone controls off and keep the settings
    Off,
    /// Set bass, treble and the equalizer back to 0
    Flat,
}

/// `1k=-2` as the number of the band and its gain.
fn parse_band(text: &str) -> Result<(usize, f32)> {
    let (hz, db) = text
        .split_once('=')
        .with_context(|| format!("{text:?} is not HZ=DB, such as 1k=-2"))?;
    let hz = hz.trim().to_ascii_lowercase();
    let frequency = match hz.strip_suffix('k') {
        Some(k) => k.parse::<f32>().map(|k| k * 1000.0),
        None => hz.parse(),
    };
    let band = frequency
        .ok()
        .and_then(|hz| EQUALIZER_HZ.iter().position(|b| *b == hz));
    let Some(band) = band else {
        bail!(
            "the equalizer has no band at {hz:?}: use 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k or 16k"
        );
    };
    let db = db
        .trim()
        .parse()
        .with_context(|| format!("{db:?} is not a number of dB"))?;
    Ok((band, db))
}

fn signed(db: f32) -> String {
    if db > 0.0 {
        format!("+{db} dB")
    } else {
        format!("{db} dB")
    }
}

/// One line for `processing show`.
pub(crate) fn summary(tone: &Value) -> String {
    let Ok(tone) = serde_json::from_value::<ToneSettings>(tone.clone()) else {
        return "unknown".into();
    };
    if !tone.enabled {
        return "off".into();
    }
    let mut parts = Vec::new();
    for (name, db) in [("bass", tone.bass_db), ("treble", tone.treble_db)] {
        if db != 0.0 {
            parts.push(format!("{name} {}", signed(db)));
        }
    }
    if tone.equalizer_db.iter().any(|db| *db != 0.0) {
        parts.push("equalizer".into());
    }
    if parts.is_empty() {
        return "flat".into();
    }
    parts.join(", ")
}

fn print(tone: &ToneSettings) {
    println!("Tone:       {}", if tone.enabled { "on" } else { "off" });
    println!("Bass:       {}", signed(tone.bass_db));
    println!("Treble:     {}", signed(tone.treble_db));
    if tone.equalizer_db.iter().all(|db| *db == 0.0) {
        println!("Equalizer:  flat");
        return;
    }
    println!("Equalizer:");
    for (hz, db) in EQUALIZER_HZ.iter().zip(tone.equalizer_db) {
        let hz = if *hz < 1000.0 {
            format!("{hz} Hz")
        } else {
            format!("{} kHz", hz / 1000.0)
        };
        println!("  {hz:<9} {}", signed(db));
    }
}

pub async fn run(client: &ApiClient, cmd: ToneCommands) -> Result<()> {
    let mut cfg = client.get("/processing").await?;
    if !cfg["tone"].is_object() {
        bail!("this daemon has no tone controls yet: update it");
    }
    let mut tone: ToneSettings = serde_json::from_value(cfg["tone"].clone())?;
    match cmd {
        ToneCommands::Show { json } => {
            if json {
                println!("{}", serde_json::to_string_pretty(&cfg["tone"])?);
            } else {
                print(&tone);
            }
            return Ok(());
        }
        ToneCommands::Set { bass, treble, band } => {
            if bass.is_none() && treble.is_none() && band.is_empty() {
                bail!("nothing to change: give --bass, --treble or --band");
            }
            tone.enabled = true;
            tone.bass_db = bass.unwrap_or(tone.bass_db);
            tone.treble_db = treble.unwrap_or(tone.treble_db);
            for text in &band {
                let (band, db) = parse_band(text)?;
                tone.equalizer_db[band] = db;
            }
        }
        ToneCommands::On => tone.enabled = true,
        ToneCommands::Off => tone.enabled = false,
        ToneCommands::Flat => tone = ToneSettings::default(),
    }
    tone.validate().map_err(anyhow::Error::msg)?;
    cfg["tone"] = json!(tone);
    client.post("/processing", Some(cfg)).await?;
    print(&tone);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bands_by_their_usual_names() {
        assert_eq!(parse_band("31=3").unwrap(), (0, 3.0));
        assert_eq!(parse_band("1k=-2.5").unwrap(), (5, -2.5));
        assert_eq!(parse_band("16000=12").unwrap(), (9, 12.0));
        for bad in ["1k", "1k=", "300=2", "=2", "bass=2"] {
            assert!(parse_band(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn test_summary() {
        let text = |tone| summary(&tone);
        assert_eq!(text(json!({})), "flat");
        assert_eq!(text(json!({ "enabled": false, "bass_db": 3 })), "off");
        let all = json!({ "bass_db": 3, "treble_db": -1.5, "equalizer_db": [0, 1, 0, 0, 0, 0, 0, 0, 0, 0] });
        assert_eq!(text(all), "bass +3 dB, treble -1.5 dB, equalizer");
    }
}
