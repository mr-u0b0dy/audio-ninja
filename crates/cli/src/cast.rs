// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja cast`: Google Cast speakers and speaker groups as stereo
//! zones.

use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::dlna::state_label;
use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum CastCommands {
    /// List the devices and groups the daemon has found
    List {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Listen for devices now (takes a few seconds)
    Search,
    /// Play the whole layout on a device as a stereo zone
    Add {
        /// Device: its name, its id or `cast:<id>`
        device: String,
    },
    /// Take a device out of the stereo zones (it stops)
    Remove {
        /// Device: its name, its id or `cast:<id>`
        device: String,
    },
    /// Play on a device in the zones again, after something else took it
    Start {
        /// Device: its name, its id or `cast:<id>`
        device: String,
    },
    /// Set how much the device buffers, in ms: its delay behind the other
    /// outputs, beyond the 200 ms sent early
    Delay {
        /// Device: its name, its id or `cast:<id>`
        device: String,
        /// Buffering in ms (0-30000)
        ms: u32,
    },
    /// Choose the stream format: wav, flac or auto (wav)
    Format {
        /// Device: its name, its id or `cast:<id>`
        device: String,
        format: String,
    },
    /// Show or set the device's volume (0-100)
    Volume {
        /// Device: its name, its id or `cast:<id>`
        device: String,
        volume: Option<u8>,
    },
}

/// The id of the device `arg` names, by sink id, id or name.
fn find(list: &Value, arg: &str) -> Result<String> {
    let devices: Vec<(&str, &str)> = list["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| Some((d["device_id"].as_str()?, d["name"].as_str()?)))
        .collect();
    let id = arg.strip_prefix("cast:").unwrap_or(arg);
    if devices.iter().any(|(i, _)| *i == id) {
        return Ok(id.to_string());
    }
    let by_name: Vec<&str> = devices
        .iter()
        .filter(|(_, name)| name.to_lowercase() == arg.to_lowercase())
        .map(|(id, _)| *id)
        .collect();
    match by_name.as_slice() {
        [id] => Ok(id.to_string()),
        [] => bail!("no Cast device {arg:?}; see `audio-ninja cast list`"),
        _ => bail!("more than one Cast device is called {arg:?}; give its id"),
    }
}

/// The table of devices, and what to know about them.
fn list_text(v: &Value) -> String {
    let mut out = String::new();
    let devices = v["devices"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if v["enabled"] != true {
        out.push_str("Google Cast is off in this daemon.\n");
    } else if devices.is_empty() {
        out.push_str("No Cast devices found yet. Try `audio-ninja cast search`.\n");
    } else {
        out.push_str(&format!(
            "{:<24} {:<36} {:>8} {:>6}  state\n",
            "name", "device id", "delay ms", "format"
        ));
        for d in devices {
            let name = d["name"].as_str().unwrap_or("?");
            let group = if d["group"] == true { " (group)" } else { "" };
            let format = d["playing_format"]
                .as_str()
                .or(d["format"].as_str())
                .unwrap_or("auto");
            out.push_str(&format!(
                "{:<24} {:<36} {:>8} {:>6}  {}\n",
                format!("{name}{group}"),
                d["device_id"].as_str().unwrap_or("?"),
                d["latency_ms"].as_u64().unwrap_or(0),
                format,
                state_label(d)
            ));
        }
        out.push_str("\nEach is a stereo zone: it plays a stereo downmix of the whole layout.\n");
    }
    if let Some(w) = v["warning"].as_str() {
        out.push_str(&format!("\nNote: {w}\n"));
    }
    out
}

/// Put `cast:<id>` in the zones, or take it out.
async fn set_zone(client: &ApiClient, id: &str, on: bool) -> Result<()> {
    let zone = format!("cast:{id}");
    let mut zones: Vec<String> = client.get("/zones").await?["zones"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|z| z.as_str().map(str::to_string))
        .filter(|z| on || *z != zone)
        .collect();
    if on && !zones.contains(&zone) {
        zones.push(zone);
    }
    let v = client
        .post("/zones", Some(json!({ "zones": zones })))
        .await?;
    for w in v["warnings"].as_array().into_iter().flatten() {
        println!("Warning: {}", w.as_str().unwrap_or(""));
    }
    Ok(())
}

pub async fn cast(client: &ApiClient, cmd: CastCommands) -> Result<()> {
    let device = match &cmd {
        CastCommands::List { json } => {
            let v = client.get("/cast").await?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                print!("{}", list_text(&v));
            }
            return Ok(());
        }
        CastCommands::Search => {
            println!("Listening...");
            print!("{}", list_text(&client.post("/cast/search", None).await?));
            return Ok(());
        }
        CastCommands::Add { device }
        | CastCommands::Remove { device }
        | CastCommands::Start { device }
        | CastCommands::Delay { device, .. }
        | CastCommands::Format { device, .. }
        | CastCommands::Volume { device, .. } => device,
    };
    let id = find(&client.get("/cast").await?, device)?;
    let path = format!("/cast/{id}");
    match cmd {
        CastCommands::List { .. } | CastCommands::Search => {}
        CastCommands::Add { .. } => {
            set_zone(client, &id, true).await?;
            println!("cast:{id} plays the layout as a stereo zone, a few seconds behind the rest; it starts when audio plays.");
        }
        CastCommands::Remove { .. } => {
            set_zone(client, &id, false).await?;
            println!("cast:{id} is no longer a zone.");
        }
        CastCommands::Start { .. } => {
            let d = client.post(&format!("{path}/start"), None).await?;
            println!("Starting {}.", d["name"].as_str().unwrap_or("the device"));
        }
        CastCommands::Delay { ms, .. } => {
            let d = client.post(&path, Some(json!({ "buffer_ms": ms }))).await?;
            println!(
                "Buffering {} ms: heard {} ms after the other outputs.",
                d["buffer_ms"], d["latency_ms"]
            );
        }
        CastCommands::Format { format, .. } => {
            client
                .post(&path, Some(json!({ "format": format })))
                .await?;
            println!("Format: {format}");
        }
        CastCommands::Volume { volume, .. } => {
            let path = format!("{path}/volume");
            let v = match volume {
                Some(v) => client.post(&path, Some(json!({ "volume": v }))).await?,
                None => client.get(&path).await?,
            };
            println!("Volume: {}", v["volume"]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Value {
        json!({ "enabled": true, "devices": [
            { "device_id": "a1", "name": "Küche", "group": false, "state": "playing",
              "online": true, "latency_ms": 2800, "playing_format": "wav" },
            { "device_id": "b2", "name": "Den", "group": true, "state": "taken_over",
              "online": true, "latency_ms": 4300, "last_error": "something else plays on it" },
            { "device_id": "c3", "name": "Den", "group": false, "state": "idle", "online": false },
        ]})
    }

    #[test]
    fn test_find_by_id_and_name() {
        let l = list();
        assert_eq!(find(&l, "cast:a1").unwrap(), "a1");
        assert_eq!(find(&l, "a1").unwrap(), "a1");
        assert_eq!(find(&l, "KÜCHE").unwrap(), "a1");
        assert!(find(&l, "Den").is_err(), "two devices share the name");
        assert!(find(&l, "Attic").is_err());
    }

    #[test]
    fn test_list() {
        let text = list_text(&list());
        assert!(text.contains("Den (group)"), "{text}");
        assert!(
            text.contains("taken_over (something else plays on it)"),
            "{text}"
        );
        assert!(text.contains("idle, not seen"), "{text}");
        let none = json!({ "enabled": true, "devices": [], "warning": "loopback only" });
        let text = list_text(&none);
        assert!(text.contains("cast search") && text.contains("Note: loopback only"));
        assert!(list_text(&json!({ "enabled": false })).contains("off"));
    }
}
