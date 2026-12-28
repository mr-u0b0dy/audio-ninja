// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja sendspin`: the Sendspin players that Audio Ninja plays on,
//! and pairing them.

use std::io::Write;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

const LOOK: Duration = Duration::from_millis(500);
/// Longer than a player waits for its button to be pressed.
const PATIENCE: Duration = Duration::from_secs(6 * 60);

#[derive(Subcommand, Debug)]
pub enum SendspinCommands {
    /// List the players, and whether they are paired
    List {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Pair with a player, so that both know who the other is
    ///
    /// The player shows or speaks a code, or has one printed on it: type it
    /// here when asked. With --pairing-token, no code is needed.
    Pair {
        /// The player: its name, or the start of its id
        player: String,
        /// The player's pairing token (it starts with SP:0)
        #[arg(long, value_name = "TOKEN")]
        pairing_token: Option<String>,
    },
    /// Give up the pairing with a player
    Unpair {
        /// The player: its name, or the start of its id
        player: String,
    },
}

/// The player called `who`, or whose id starts with it.
pub(crate) fn find<'a>(all: &'a Value, who: &str) -> Result<&'a Value> {
    let all = all.as_array().map(Vec::as_slice).unwrap_or_default();
    let named = |p: &&Value| {
        let id = p["id"].as_str().unwrap_or_default();
        p["name"].as_str() == Some(who) || !who.is_empty() && id.starts_with(who)
    };
    match all.iter().filter(named).collect::<Vec<_>>()[..] {
        [one] => Ok(one),
        [] => bail!("there is none called {who:?}"),
        _ => bail!("several are called {who:?}: give the start of the id"),
    }
}

fn state_label(p: &Value) -> &'static str {
    let is = |k: &str| p[k] == true;
    match () {
        () if is("forgot") => "has to be paired again",
        () if is("paired") && is("connected") => "paired",
        () if is("paired") => "paired, not connected",
        () if is("unpaired_access") => "not paired, plays anyway",
        () => "needs pairing",
    }
}

fn ask(question: &str) -> Result<String> {
    print!("{question} ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line)? == 0 {
        bail!("no code was typed");
    }
    Ok(line.trim().to_string())
}

/// Follow the pairing of player `id` until it is done.
async fn follow(client: &ApiClient, id: &str) -> Result<()> {
    let start = Instant::now();
    let mut said = String::new();
    while start.elapsed() < PATIENCE {
        let all = client.get("/sendspin/players").await?;
        let p = find(&all["players"], id).context("the player is gone")?;
        let pairing = &p["pairing"];
        match pairing["state"].as_str() {
            None if p["paired"] == true => {
                println!("Paired with {}.", p["name"].as_str().unwrap_or("it"));
                return Ok(());
            }
            None => bail!("pairing was stopped"),
            Some("failed") => {
                let why = pairing["reason"].as_str().unwrap_or("it did not work");
                bail!("not paired: {why}");
            }
            Some("waiting") => {
                let says = match pairing["message"].as_str() {
                    Some(m) => format!("The player says: {m}"),
                    None => "Waiting for the player...".to_string(),
                };
                if says != said {
                    println!("{says}");
                    said = says;
                }
            }
            Some("enter_code") => {
                if pairing["wrong_codes"].as_u64() > Some(0) {
                    println!("That was not it.");
                } else if pairing["dynamic"] == true {
                    println!("Trust the code only if you started pairing on the player itself.");
                }
                let digits = pairing["digits"].as_u64().unwrap_or(6);
                let code = ask(&format!("Code of the player ({digits} digits):"))?;
                let body = json!({ "code": code });
                let path = format!("/sendspin/players/{id}/pairing");
                if let Err(e) = client.post(&path, Some(body)).await {
                    println!("{e}");
                }
            }
            Some(_) => {}
        }
        tokio::time::sleep(LOOK).await;
    }
    client
        .delete(&format!("/sendspin/players/{id}/pairing"))
        .await?;
    bail!("not paired: the player did not answer")
}

pub async fn sendspin(client: &ApiClient, cmd: SendspinCommands) -> Result<()> {
    let all = client.get("/sendspin/players").await?;
    if all["enabled"] != true {
        bail!("the daemon runs no Sendspin server: start it with --sendspin-port 8927");
    }
    let id_of = |who: &str| -> Result<String> {
        let p = find(&all["players"], who)?;
        Ok(p["id"].as_str().context("a player without id")?.to_string())
    };
    match cmd {
        SendspinCommands::List { json: true } => {
            println!("{}", serde_json::to_string_pretty(&all["players"])?);
        }
        SendspinCommands::List { .. } => {
            println!("{:<10} {:<28} state", "id", "name");
            for p in all["players"].as_array().into_iter().flatten() {
                let id = p["id"].as_str().unwrap_or("?");
                println!(
                    "{:<10} {:<28} {}",
                    id.get(..8).unwrap_or(id),
                    p["name"].as_str().unwrap_or("?"),
                    state_label(p)
                );
            }
        }
        SendspinCommands::Pair {
            player,
            pairing_token,
        } => {
            let id = id_of(&player)?;
            let body = pairing_token.map_or_else(|| json!({}), |t| json!({ "token": t }));
            client
                .post(&format!("/sendspin/players/{id}/pairing"), Some(body))
                .await?;
            follow(client, &id).await?;
        }
        SendspinCommands::Unpair { player } => {
            let id = id_of(&player)?;
            client.delete(&format!("/sendspin/players/{id}")).await?;
            println!("The pairing is given up.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_players_are_found_by_name_or_id() {
        let all = json!([
            { "id": "AbCd1", "name": "Kitchen" },
            { "id": "AbXy2", "name": "Den" },
            { "id": "Zz", "name": "Den" },
        ]);
        assert_eq!(find(&all, "Kitchen").unwrap()["id"], "AbCd1");
        assert_eq!(find(&all, "AbX").unwrap()["id"], "AbXy2");
        for bad in ["Den", "Ab", "Attic", ""] {
            assert!(find(&all, bad).is_err(), "{bad}");
        }
        assert!(find(&Value::Null, "x").is_err());
    }

    #[test]
    fn test_state_labels() {
        let label = |v: Value| state_label(&v);
        assert_eq!(
            label(json!({ "paired": true, "connected": true })),
            "paired"
        );
        assert_eq!(
            label(json!({ "paired": true, "connected": true, "forgot": true })),
            "has to be paired again"
        );
        assert_eq!(label(json!({ "connected": true })), "needs pairing");
        let open = json!({ "connected": true, "unpaired_access": true });
        assert_eq!(label(open), "not paired, plays anyway");
    }
}
