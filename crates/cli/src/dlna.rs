// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja dlna`: DLNA/UPnP renderers (Sonos included) as stereo zones.

use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum DlnaCommands {
    /// List the renderers the daemon has found
    List {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Search the network now (takes a few seconds)
    Search,
    /// Play the whole layout on a renderer as a stereo zone
    Add {
        /// Renderer: its name, UDN or `dlna:<udn>` sink id
        renderer: String,
    },
    /// Take a renderer out of the stereo zones (it stops)
    Remove {
        /// Renderer: its name, UDN or `dlna:<udn>` sink id
        renderer: String,
    },
    /// Set how much the renderer buffers, in ms: its delay behind the
    /// other outputs, beyond the 200 ms sent early
    Delay {
        /// Renderer: its name, UDN or `dlna:<udn>` sink id
        renderer: String,
        /// Buffering in ms (0-30000)
        ms: u32,
    },
    /// Choose the stream format: flac, wav, l16 or auto
    Format {
        /// Renderer: its name, UDN or `dlna:<udn>` sink id
        renderer: String,
        format: String,
    },
    /// Show or set the renderer's volume (0-100)
    Volume {
        /// Renderer: its name, UDN or `dlna:<udn>` sink id
        renderer: String,
        volume: Option<u8>,
    },
}

/// The renderer `arg` names, by sink id, UDN or name.
fn find<'a>(list: &'a Value, arg: &str) -> Result<&'a Value> {
    let renderers = list["renderers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let udn = arg.strip_prefix("dlna:").unwrap_or(arg);
    if let Some(r) = renderers.iter().find(|r| r["udn"] == udn) {
        return Ok(r);
    }
    let by_name: Vec<&Value> = renderers
        .iter()
        .filter(|r| {
            r["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(arg))
        })
        .collect();
    match by_name.as_slice() {
        [r] => Ok(r),
        [] => bail!("no renderer {arg:?}; see `audio-ninja dlna list`"),
        _ => bail!("more than one renderer is called {arg:?}; give its UDN"),
    }
}

/// A renderer's state in a word or two.
pub fn state_label(r: &Value) -> String {
    let state = r["state"].as_str().unwrap_or("?");
    let mut s = if r["online"] == true {
        state.to_string()
    } else {
        format!("{state}, not seen")
    };
    if let Some(e) = r["last_error"].as_str() {
        s.push_str(&format!(" ({e})"));
    }
    s
}

fn print_list(v: &Value) {
    if v["enabled"] != true {
        println!(
            "DLNA renderers are off (the daemon runs with --no-dlna-search and none are saved)."
        );
    }
    let renderers = v["renderers"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if renderers.is_empty() {
        println!("No renderers found yet. Try `audio-ninja dlna search`.");
    } else {
        println!(
            "{:<44} {:<20} {:>8} {:>6}  state",
            "sink (Stereo zone)", "name", "delay ms", "format"
        );
        for r in renderers {
            let format = r["playing_format"]
                .as_str()
                .or(r["format"].as_str())
                .unwrap_or("auto");
            println!(
                "{:<44} {:<20} {:>8} {:>6}  {}",
                r["id"].as_str().unwrap_or("?"),
                r["name"].as_str().unwrap_or("?"),
                r["latency_ms"].as_u64().unwrap_or(0),
                format,
                state_label(r)
            );
        }
        println!(
            "\nEach renderer is a stereo zone: it plays a stereo downmix of the whole layout."
        );
    }
    if let Some(w) = v["warning"].as_str() {
        println!("\nNote: {w}");
    }
}

async fn set_zones(client: &ApiClient, zones: Vec<String>) -> Result<()> {
    let v = client
        .post("/zones", Some(json!({ "zones": zones })))
        .await?;
    for w in v["warnings"].as_array().into_iter().flatten() {
        println!("Warning: {}", w.as_str().unwrap_or(""));
    }
    Ok(())
}

pub async fn dlna(client: &ApiClient, cmd: DlnaCommands) -> Result<()> {
    match cmd {
        DlnaCommands::List { json } => {
            let v = client.get("/dlna").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                print_list(&v);
            }
        }
        DlnaCommands::Search => {
            println!("Searching...");
            print_list(&client.post("/dlna/search", None).await?);
        }
        DlnaCommands::Add { renderer } => {
            let list = client.get("/dlna").await?;
            let r = find(&list, &renderer)?;
            let id = r["id"].as_str().unwrap_or_default().to_string();
            let mut zones: Vec<String> = client.get("/zones").await?["zones"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|z| z.as_str().map(str::to_string))
                .collect();
            if !zones.contains(&id) {
                zones.push(id.clone());
            }
            set_zones(client, zones).await?;
            println!(
                "{} plays the layout as a stereo zone ({id}); it starts when audio plays.",
                r["name"].as_str().unwrap_or("The renderer")
            );
        }
        DlnaCommands::Remove { renderer } => {
            let list = client.get("/dlna").await?;
            let id = find(&list, &renderer)?["id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let zones: Vec<String> = client.get("/zones").await?["zones"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|z| z.as_str().map(str::to_string))
                .filter(|z| *z != id)
                .collect();
            set_zones(client, zones).await?;
            println!("{id} is no longer a zone.");
        }
        DlnaCommands::Delay { renderer, ms } => {
            let list = client.get("/dlna").await?;
            let udn = find(&list, &renderer)?["udn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let r = client
                .post(&format!("/dlna/{udn}"), Some(json!({ "buffer_ms": ms })))
                .await?;
            println!(
                "Buffering {} ms: heard {} ms after the other outputs.",
                r["buffer_ms"], r["latency_ms"]
            );
        }
        DlnaCommands::Format { renderer, format } => {
            let list = client.get("/dlna").await?;
            let udn = find(&list, &renderer)?["udn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            client
                .post(&format!("/dlna/{udn}"), Some(json!({ "format": format })))
                .await?;
            println!("Format: {format}");
        }
        DlnaCommands::Volume { renderer, volume } => {
            let list = client.get("/dlna").await?;
            let udn = find(&list, &renderer)?["udn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let v = match volume {
                Some(v) => {
                    client
                        .post(&format!("/dlna/{udn}/volume"), Some(json!({ "volume": v })))
                        .await?
                }
                None => client.get(&format!("/dlna/{udn}/volume")).await?,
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
        json!({ "renderers": [
            { "id": "dlna:RINCON_1", "udn": "RINCON_1", "name": "Kitchen", "state": "playing", "online": true },
            { "id": "dlna:abc", "udn": "abc", "name": "Den", "state": "error", "online": false,
              "last_error": "Play: HTTP 500" },
            { "id": "dlna:def", "udn": "def", "name": "Den", "state": "idle", "online": true },
        ]})
    }

    #[test]
    fn test_find_by_id_udn_and_name() {
        let l = list();
        assert_eq!(find(&l, "dlna:RINCON_1").unwrap()["name"], "Kitchen");
        assert_eq!(find(&l, "RINCON_1").unwrap()["name"], "Kitchen");
        assert_eq!(find(&l, "kitchen").unwrap()["udn"], "RINCON_1");
        assert!(find(&l, "Den").is_err(), "two renderers share the name");
        assert!(find(&l, "Attic").is_err());
    }

    #[test]
    fn test_state_labels() {
        let l = list();
        assert_eq!(state_label(&l["renderers"][0]), "playing");
        assert_eq!(
            state_label(&l["renderers"][1]),
            "error, not seen (Play: HTTP 500)"
        );
    }
}
