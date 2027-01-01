// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja library list|queue|upload|folders|add|…`: the music library
//! on the daemon's computer, and files sent to it.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::{read_response, ApiClient};

#[derive(Subcommand, Debug)]
pub enum LibraryCommands {
    /// List a library folder, or the library's folders
    List {
        /// Library path, like `music/An Album` (see the list above it)
        #[arg(default_value = "")]
        path: String,
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Add a track, or every track in a folder, to the queue
    Queue {
        /// Library path of a track or folder
        path: String,
        /// Play it now
        #[arg(long)]
        play: bool,
    },
    /// Send an audio file from this computer to the daemon
    Upload {
        file: PathBuf,
        /// Add it to the queue
        #[arg(long)]
        queue: bool,
        /// Add it to the queue and play it now
        #[arg(long)]
        play: bool,
    },
    /// Delete an uploaded file
    Delete {
        /// Its name in `library list uploads`
        name: String,
    },
    /// Show the folders in the library, and the upload limits
    Folders {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Add a folder of the daemon's computer to the library
    Add {
        /// The folder; a full path if the daemon is on another computer
        path: PathBuf,
        /// What to call it [default: the folder's name]
        #[arg(long)]
        name: Option<String>,
    },
    /// Take a folder out of the library (its files stay)
    Remove {
        /// Its id in `library folders`
        id: String,
    },
    /// Change how uploads are kept
    Uploads {
        /// Accept uploads: `on` or `off`
        #[arg(long, value_parser = parse_on_off)]
        accept: Option<bool>,
        /// Largest file accepted, in MB
        #[arg(long, value_name = "MB")]
        max_file: Option<u32>,
        /// Largest size of all uploads; the oldest are deleted to make room
        #[arg(long, value_name = "MB")]
        max_total: Option<u32>,
        /// Delete uploads after this many days; 0 keeps them
        #[arg(long, value_name = "DAYS")]
        keep_days: Option<u32>,
    },
    /// Read the tags of new and changed files now
    Rescan,
}

fn parse_on_off(text: &str) -> Result<bool, String> {
    match text {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err("give on or off".into()),
    }
}

/// Percent-encode `text` for one part of a URL.
pub(crate) fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("-")
}

/// `3:07`, or `1:02:03`.
fn duration(secs: Option<f64>) -> String {
    let Some(secs) = secs else { return "-".into() };
    let s = secs.round() as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

fn print_list(list: &Value) {
    let (folders, tracks) = (rows(&list["folders"]), rows(&list["tracks"]));
    for f in folders {
        let note = if f["available"] == false {
            "  (not available)"
        } else {
            ""
        };
        println!("{}/{note}", text(f, "path"));
    }
    for t in tracks {
        println!(
            "{}\n    {} | {} | {} | {} {}",
            text(t, "path"),
            text(t, "title"),
            text(t, "artist"),
            text(t, "album"),
            duration(t["duration_secs"].as_f64()),
            if t["status"] == "unreadable" {
                "cannot be played"
            } else {
                t["layout"].as_str().unwrap_or("")
            },
        );
    }
    if folders.is_empty() && tracks.is_empty() {
        println!("Nothing to play here.");
    }
    if list["path"] == "" && folders.iter().all(|f| f["path"] == "uploads") {
        println!("Add a music folder with `audio-ninja library add <folder>`.");
    }
    if list["truncated"] == true {
        println!("… and more; this folder is too large to list whole.");
    }
}

fn print_settings(s: &Value) {
    let folders = rows(&s["folders"]);
    if folders.is_empty() {
        println!("No music folders. Add one with `audio-ninja library add <folder>`.");
    }
    for f in folders {
        println!(
            "{:<20} {}  {}",
            text(f, "id"),
            text(f, "name"),
            text(f, "path")
        );
        if let Some(e) = f["error"].as_str() {
            println!("{:<20} not available: {e}", "");
        }
    }
    let u = &s["uploads"];
    match u["error"].as_str() {
        Some(e) => println!("Uploads: {e}"),
        None => println!(
            "Uploads: {} files, {} MB of {} MB, in {}\n  files up to {} MB; {}",
            u["files"],
            u["used_bytes"].as_u64().unwrap_or(0) / (1024 * 1024),
            u["max_total_mb"],
            text(u, "path"),
            u["max_file_mb"],
            match u["keep_days"].as_u64() {
                Some(0) | None => "kept until there is no room".to_string(),
                Some(d) => format!("deleted after {d} days"),
            },
        ),
    }
    if s["index"]["scanning"] == true {
        println!(
            "Still reading tags ({} tracks so far).",
            s["index"]["tracks"]
        );
    }
}

impl ApiClient {
    /// POST a file as the body, read from disk as it is sent.
    pub(crate) async fn send_file(
        &self,
        path: &str,
        file: tokio::fs::File,
        len: u64,
    ) -> Result<Value> {
        let url = format!("{}/api/v1{}", self.base_url, path);
        let response = self
            .authorized(self.client.post(&url))
            .header("content-type", "application/octet-stream")
            .header("content-length", len)
            .body(file)
            .send()
            .await
            .context("Failed to send the file")?;
        read_response(response).await
    }
}

async fn queue(client: &ApiClient, path: &str, play: bool) -> Result<()> {
    let body = json!({ "path": path, "play": play });
    let added = client.post("/library/queue", Some(body)).await?;
    let items = rows(&added["items"]);
    match items {
        [one] => println!("Queued {:?}", text(one, "title")),
        many => println!("Queued {} tracks", many.len()),
    }
    if let (true, Some(first)) = (play, items.first()) {
        println!("Playing {:?}", text(first, "title"));
    }
    Ok(())
}

pub async fn run(client: &ApiClient, cmd: LibraryCommands) -> Result<()> {
    match cmd {
        LibraryCommands::List { path, json } => {
            let path = path.trim_end_matches('/');
            let list = client
                .get(&format!("/library?path={}", encode(path)))
                .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                print_list(&list);
            }
        }
        LibraryCommands::Queue { path, play } => {
            queue(client, path.trim_end_matches('/'), play).await?;
        }
        LibraryCommands::Upload {
            file,
            queue: add,
            play,
        } => {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .with_context(|| format!("{} has no usable name", file.display()))?;
            // The limit is checked first: a daemon that refuses a large body
            // hangs up, which looks like a broken connection.
            let settings = client.get("/library/folders").await?;
            let open = tokio::fs::File::open(&file)
                .await
                .with_context(|| format!("could not read {}", file.display()))?;
            let len = open.metadata().await?.len();
            let limit = settings["uploads"]["max_file_mb"].as_u64();
            if let Some(mb) = limit.filter(|mb| mb * 1024 * 1024 < len) {
                bail!(
                    "{} is larger than the {mb} MB the daemon accepts",
                    file.display()
                );
            }
            let done = client
                .send_file(&format!("/library/upload?name={}", encode(name)), open, len)
                .await?;
            let path = text(&done["track"], "path");
            println!("Uploaded {path}");
            if add || play {
                queue(client, path, play).await?;
            }
        }
        LibraryCommands::Delete { name } => {
            let name = name.trim_start_matches("uploads/");
            client
                .delete(&format!("/library/uploads/{}", encode(name)))
                .await?;
            println!("Deleted {name}");
        }
        LibraryCommands::Folders { json } => {
            let settings = client.get("/library/folders").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&settings)?);
            } else {
                print_settings(&settings);
            }
        }
        LibraryCommands::Add { path, name } => {
            // `~/Music` is left to the daemon, for when it is elsewhere.
            let path = if path.starts_with("~") {
                path
            } else {
                std::path::absolute(&path).unwrap_or(path)
            };
            let body = json!({ "path": path, "name": name });
            let folder = client.post("/library/folders", Some(body)).await?;
            let id = text(&folder, "id");
            println!("Added {:?} ({id})", text(&folder, "name"));
            println!("See it with `audio-ninja library list {id}`");
        }
        LibraryCommands::Remove { id } => {
            client
                .delete(&format!("/library/folders/{}", encode(&id)))
                .await?;
            println!("Took {id} out of the library; its files stay where they are");
        }
        LibraryCommands::Uploads {
            accept,
            max_file,
            max_total,
            keep_days,
        } => {
            let body = json!({
                "enabled": accept,
                "max_file_mb": max_file,
                "max_total_mb": max_total,
                "keep_days": keep_days,
            });
            print_settings(&client.post("/library/uploads", Some(body)).await?);
        }
        LibraryCommands::Rescan => {
            client.post("/library/rescan", None).await?;
            println!("Reading the tags of new and changed files");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_durations_and_url_parts() {
        assert_eq!(duration(Some(187.2)), "3:07");
        assert_eq!(duration(Some(3723.0)), "1:02:03");
        assert_eq!(duration(None), "-");
        assert_eq!(encode("a b/ü&.flac"), "a%20b%2F%C3%BC%26.flac");
    }
}
