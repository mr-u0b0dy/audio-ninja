// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja layout list|presets|save|new|use|…`: saved and preset
//! speaker layouts.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum SavedLayoutCommands {
    /// List the saved layouts
    List {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// List the ready-made layouts, by group
    Presets {
        /// Print JSON instead of tables
        #[arg(long)]
        json: bool,
    },
    /// Save the layout in use under a name
    Save { name: String },
    /// Save a copy of a preset under a name, to change later
    New {
        /// Layout preset (stereo, 5.1, …; see `layout presets`)
        preset: String,
        name: String,
    },
    /// Switch to a saved layout (also while audio plays)
    Use {
        /// Saved layout: its name or id
        layout: String,
    },
    /// Rename a saved layout (its id stays)
    Rename {
        /// Saved layout: its name or id
        layout: String,
        name: String,
    },
    /// Delete a saved layout
    Delete {
        /// Saved layout: its name or id
        layout: String,
    },
    /// Write a saved layout to a file, to share it
    Export {
        /// Saved layout: its name or id
        layout: String,
        /// File to write (`-` for standard output) [default: the id and `.layout.json`]
        file: Option<PathBuf>,
    },
    /// Save the layout in an exported file
    Import { file: PathBuf },
}

/// The saved layout `arg` names, by id or name.
fn find<'a>(list: &'a Value, arg: &str) -> Result<&'a Value> {
    let layouts = rows(list);
    if let Some(l) = layouts.iter().find(|l| l["id"] == arg) {
        return Ok(l);
    }
    let named: Vec<&Value> = layouts
        .iter()
        .filter(|l| {
            l["name"]
                .as_str()
                .is_some_and(|n| n.to_lowercase() == arg.to_lowercase())
        })
        .collect();
    match named.as_slice() {
        [l] => Ok(l),
        [] => bail!("no saved layout {arg:?}; see `audio-ninja layout list`"),
        _ => bail!("more than one layout is called {arg:?}; give its id"),
    }
}

fn rows(list: &Value) -> &[Value] {
    list["layouts"].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("?")
}

fn print_list(list: &Value) {
    let layouts = rows(list);
    if layouts.is_empty() {
        println!("No saved layouts. Save the one in use with `audio-ninja layout save <name>`.");
        return;
    }
    println!("  {:<24} {:<24} {:>8}  based on", "id", "name", "speakers");
    for l in layouts {
        println!(
            "{} {:<24} {:<24} {:>8}  {}",
            if l["active"] == true { '*' } else { ' ' },
            text(l, "id"),
            text(l, "name"),
            l["speaker_count"],
            l["based_on"].as_str().unwrap_or("-"),
        );
    }
}

fn print_presets(list: &Value) {
    let array = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let presets = array(&list["presets"]);
    println!("Use one with `audio-ninja layout set <id>`.");
    for group in array(&list["groups"]) {
        println!(
            "\n{}: {}",
            text(&group, "name"),
            text(&group, "description")
        );
        println!("  {:<14} {:>8}  name", "id", "speakers");
        for p in &presets {
            if array(&p["groups"]).contains(&group["id"]) {
                println!(
                    "  {:<14} {:>8}  {}",
                    text(p, "id"),
                    array(&p["speakers"]).len(),
                    text(p, "name"),
                );
            }
        }
    }
}

pub async fn run(client: &ApiClient, cmd: SavedLayoutCommands) -> Result<()> {
    let id_of = |arg: String| async move {
        let list = client.get("/layouts").await?;
        find(&list, &arg).map(|l| text(l, "id").to_string())
    };
    match cmd {
        SavedLayoutCommands::List { json } => {
            let list = client.get("/layouts").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                print_list(&list);
            }
        }
        SavedLayoutCommands::Presets { json } => {
            let list = client.get("/layouts/presets").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                print_presets(&list);
            }
        }
        SavedLayoutCommands::Save { name } => {
            let l = client
                .post("/layouts", Some(json!({ "name": name })))
                .await?;
            println!("Saved the layout in use as {name:?} ({})", text(&l, "id"));
        }
        SavedLayoutCommands::New { preset, name } => {
            let body = json!({ "preset": preset, "name": name });
            let l = client.post("/layouts", Some(body)).await?;
            let id = text(&l, "id");
            println!("Saved a copy of {preset} as {name:?} ({id})");
            println!("Switch to it with `audio-ninja layout use {id}`");
        }
        SavedLayoutCommands::Use { layout } => {
            let id = id_of(layout).await?;
            let l = client
                .post(&format!("/layouts/{id}/activate"), None)
                .await?;
            println!("Playing on {:?}", text(&l, "name"));
            let missing: Vec<&str> = l["needs_wiring"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if !missing.is_empty() {
                println!("Not wired to an output yet: {}", missing.join(", "));
            }
        }
        SavedLayoutCommands::Rename { layout, name } => {
            let id = id_of(layout).await?;
            client
                .put(&format!("/layouts/{id}"), json!({ "name": name }))
                .await?;
            println!("Renamed {id} to {name:?}");
        }
        SavedLayoutCommands::Delete { layout } => {
            let id = id_of(layout).await?;
            client.delete(&format!("/layouts/{id}")).await?;
            println!("Deleted {id}");
        }
        SavedLayoutCommands::Export { layout, file } => {
            let id = id_of(layout).await?;
            let content = client.get_text(&format!("/layouts/{id}/export")).await?;
            let file = file.unwrap_or_else(|| format!("{id}.layout.json").into());
            if file.as_os_str() == "-" {
                print!("{content}");
            } else {
                std::fs::write(&file, content)
                    .with_context(|| format!("could not write {}", file.display()))?;
                println!("Wrote {}", file.display());
            }
        }
        SavedLayoutCommands::Import { file } => {
            let content = std::fs::read_to_string(&file)
                .with_context(|| format!("could not read {}", file.display()))?;
            let body: Value = serde_json::from_str(&content)
                .with_context(|| format!("{} is not a layout file", file.display()))?;
            let l = client.post("/layouts/import", Some(body)).await?;
            let id = text(&l, "id");
            println!("Imported {:?} ({id})", text(&l, "name"));
            println!("Switch to it with `audio-ninja layout use {id}`");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_layouts_are_found_by_id_or_unique_name() {
        let list = json!({"layouts": [
            {"id": "sofa", "name": "Sofa"},
            {"id": "den", "name": "Süd"},
            {"id": "den-2", "name": "süd"}
        ]});
        assert_eq!(find(&list, "SOFA").unwrap()["id"], "sofa");
        assert_eq!(find(&list, "den-2").unwrap()["id"], "den-2");
        assert!(find(&list, "SÜD").unwrap_err().to_string().contains("id"));
        assert!(find(&list, "x").is_err());
    }
}
