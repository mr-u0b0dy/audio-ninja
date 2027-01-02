// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja queue …` and `audio-ninja playlist …`: what plays next, and
//! what is saved to play again.

use anyhow::{bail, Result};
use clap::{Subcommand, ValueEnum};
use serde_json::{json, Value};

use crate::library::encode;
use crate::ApiClient;

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

#[derive(Subcommand, Debug)]
pub enum QueueCommands {
    /// Show what is in the queue, and whether it is shuffled or repeats
    List {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Play the queue from its current item, or from another
    Play {
        /// The item's number in `queue list`
        number: Option<usize>,
    },
    /// Play the next item
    Next,
    /// Play the item before this one
    Previous,
    /// Mix what is still to come; `off` gives the queue its order back
    Shuffle { state: OnOff },
    /// Play the whole queue again after its last item, or one item over and over
    Repeat {
        #[arg(value_parser = ["off", "all", "one"])]
        what: String,
    },
    /// Take everything out of the queue
    Clear,
}

#[derive(Subcommand, Debug)]
pub enum PlaylistCommands {
    /// Show the playlists
    List {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Show what is in a playlist
    Show {
        /// Its name or id
        playlist: String,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Save what is in the queue as a playlist
    Save {
        name: String,
        /// Take the place of the playlist that has this name already
        #[arg(long, conflicts_with = "empty")]
        replace: bool,
        /// Make an empty one, to add to
        #[arg(long)]
        empty: bool,
    },
    /// Play a playlist in place of the queue
    Play {
        /// Its name or id
        playlist: String,
    },
    /// Add a playlist to the end of the queue
    Queue {
        /// Its name or id
        playlist: String,
    },
    /// Add a track, or every track of a folder, album or artist, to a playlist
    Add {
        /// Its name or id
        playlist: String,
        /// Library path of a track or folder, as in `library list`, the
        /// `artist:…` or `album:…` of a `library search`, or the web address
        /// of a radio station
        what: String,
    },
    /// Take a track out of a playlist
    Remove {
        /// Its name or id
        playlist: String,
        /// The track's number in `playlist show`
        number: usize,
    },
    /// Give a playlist another name (its id stays)
    Rename {
        /// Its name or id
        playlist: String,
        name: String,
    },
    /// Delete a playlist (the music stays)
    Delete {
        /// Its name or id
        playlist: String,
    },
}

fn rows<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("?")
}

/// What to call an item: its title, or else where it is.
fn title(item: &Value) -> &str {
    ["title", "library", "file", "url"]
        .iter()
        .find_map(|key| item[key].as_str())
        .unwrap_or("?")
}

fn tracks(n: usize) -> String {
    format!("{n} track{}", if n == 1 { "" } else { "s" })
}

/// The item numbered `number`, counted from 1.
fn numbered(list: &Value, number: usize) -> Result<&Value> {
    let items = rows(list, "items");
    let item = number.checked_sub(1).and_then(|i| items.get(i));
    match item {
        Some(item) => Ok(item),
        None => bail!(
            "there is no number {number}: it has {}",
            tracks(items.len())
        ),
    }
}

fn print_items(list: &Value) {
    for (i, item) in rows(list, "items").iter().enumerate() {
        let now = list["current_index"] == json!(i);
        let mark = if now { '*' } else { ' ' };
        println!("{mark} {:>3}  {}", i + 1, title(item));
    }
}

fn print_queue(q: &Value) {
    if rows(q, "items").is_empty() {
        println!("The queue is empty.");
    }
    print_items(q);
    let shuffle = if q["shuffle"] == true { "on" } else { "off" };
    println!("Shuffle: {shuffle}, repeat: {}", text(q, "repeat"));
}

fn print_playing(answer: &Value) {
    println!("Playing {:?}", title(&answer["playing"]));
}

pub async fn run(client: &ApiClient, cmd: QueueCommands) -> Result<()> {
    match cmd {
        QueueCommands::List { json } => {
            let q = client.get("/queue").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&q)?);
            } else {
                print_queue(&q);
            }
        }
        QueueCommands::Play { number } => {
            let body = match number {
                Some(n) => json!({ "id": numbered(&client.get("/queue").await?, n)?["id"] }),
                None => json!({}),
            };
            print_playing(&client.post("/queue/play", Some(body)).await?);
        }
        QueueCommands::Next => print_playing(&client.post("/queue/next", None).await?),
        QueueCommands::Previous => print_playing(&client.post("/queue/previous", None).await?),
        QueueCommands::Shuffle { state } => {
            let on = matches!(state, OnOff::On);
            client
                .post("/queue/mode", Some(json!({ "shuffle": on })))
                .await?;
            println!("Shuffle is {}", if on { "on" } else { "off" });
        }
        QueueCommands::Repeat { what } => {
            client
                .post("/queue/mode", Some(json!({ "repeat": what })))
                .await?;
            println!(
                "{}",
                match what.as_str() {
                    "all" => "The queue repeats",
                    "one" => "The current item repeats",
                    _ => "Nothing repeats",
                }
            );
        }
        QueueCommands::Clear => {
            client.delete("/queue").await?;
            println!("The queue is empty");
        }
    }
    Ok(())
}

/// The playlist `arg` names, by id or name.
fn find<'a>(list: &'a Value, arg: &str) -> Result<&'a Value> {
    let all = rows(list, "playlists");
    let named = |p: &&Value| text(p, "name").to_lowercase() == arg.to_lowercase();
    match all
        .iter()
        .find(named)
        .or(all.iter().find(|p| p["id"] == arg))
    {
        Some(p) => Ok(p),
        None => bail!("there is no playlist {arg:?}; see `audio-ninja playlist list`"),
    }
}

pub async fn playlists(client: &ApiClient, cmd: PlaylistCommands) -> Result<()> {
    // Its name, and its path in the API.
    let look_up = |arg: String| async move {
        let list = client.get("/playlists").await?;
        let found = find(&list, &arg)?;
        let path = format!("/playlists/{}", encode(text(found, "id")));
        Ok::<_, anyhow::Error>((text(found, "name").to_string(), path))
    };
    match cmd {
        PlaylistCommands::List { json } => {
            let list = client.get("/playlists").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
                return Ok(());
            }
            for p in rows(&list, "playlists") {
                let count = p["item_count"].as_u64().unwrap_or(0) as usize;
                println!("{:<30} {}", text(p, "name"), tracks(count));
            }
            if rows(&list, "playlists").is_empty() {
                println!(
                    "No playlists. Save what is in the queue with `audio-ninja playlist save <name>`."
                );
            }
        }
        PlaylistCommands::Show { playlist, json } => {
            let (name, path) = look_up(playlist).await?;
            let list = client.get(&path).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                println!("{name}, {}", tracks(rows(&list, "items").len()));
                print_items(&list);
            }
        }
        PlaylistCommands::Save {
            name,
            replace,
            empty,
        } => {
            let body = json!({ "name": name, "replace": replace, "empty": empty });
            let p = client.post("/playlists", Some(body)).await?;
            let count = p["item_count"].as_u64().unwrap_or(0) as usize;
            println!("Saved {:?} with {}", text(&p, "name"), tracks(count));
        }
        PlaylistCommands::Play { playlist } => {
            let (_, path) = look_up(playlist).await?;
            print_playing(&client.post(&format!("{path}/play"), None).await?);
        }
        PlaylistCommands::Queue { playlist } => {
            let (_, path) = look_up(playlist).await?;
            let added = client.post(&format!("{path}/queue"), None).await?;
            println!("Queued {}", tracks(rows(&added, "items").len()));
        }
        PlaylistCommands::Add { playlist, what } => {
            let (name, path) = look_up(playlist).await?;
            let body = if what.contains("://") {
                json!({ "url": what })
            } else {
                json!({ "library": what.trim_end_matches('/') })
            };
            let added = client.post(&format!("{path}/items"), Some(body)).await?;
            println!("Added {} to {name:?}", tracks(rows(&added, "items").len()));
        }
        PlaylistCommands::Remove { playlist, number } => {
            let (name, path) = look_up(playlist).await?;
            let list = client.get(&path).await?;
            let item = numbered(&list, number)?;
            client
                .delete(&format!("{path}/items/{}", encode(text(item, "id"))))
                .await?;
            println!("Took {:?} out of {name:?}", title(item));
        }
        PlaylistCommands::Rename { playlist, name } => {
            let (old, path) = look_up(playlist).await?;
            client.put(&path, json!({ "name": name })).await?;
            println!("Renamed {old:?} to {name:?}");
        }
        PlaylistCommands::Delete { playlist } => {
            let (name, path) = look_up(playlist).await?;
            client.delete(&path).await?;
            println!("Deleted {name:?}; its music stays where it is");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_finding_playlists_and_their_tracks() {
        let list = json!({ "playlists": [
            { "id": "evening", "name": "Evening" },
            { "id": "road-trip", "name": "evening drive" },
        ] });
        assert_eq!(find(&list, "EVENING Drive").unwrap()["id"], "road-trip");
        assert_eq!(find(&list, "road-trip").unwrap()["id"], "road-trip");
        assert!(find(&list, "road").is_err());

        let list = json!({ "items": [
            { "title": "One", "file": "/a.flac" },
            { "url": "https://radio.example/live" },
        ] });
        assert_eq!(title(numbered(&list, 1).unwrap()), "One");
        let second = numbered(&list, 2).unwrap();
        assert_eq!(title(second), "https://radio.example/live");
        for wrong in [0, 3] {
            assert!(numbered(&list, wrong).is_err());
        }
        assert_eq!(
            (tracks(1), tracks(0)),
            ("1 track".into(), "0 tracks".into())
        );
    }
}
