// SPDX-License-Identifier: Apache-2.0

//! Keeps the settings page of the documentation equal to the program: its
//! list of options, and its example of a setup file.
//!
//! After changing an option, write the page again:
//!
//! ```bash
//! UPDATE_DOCS=1 cargo test -p audio-ninja-daemon settings_page
//! ```

use audio_ninja_daemon::persist::DaemonConfig;
use clap::{ArgAction, CommandFactory};

const PAGE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs-site/src/content/docs/reference/configuration.md"
);
const START: &str = "<!-- From the program, by crates/daemon/src/docs.rs -->";
const END: &str = "<!-- By hand from here -->";

fn page() -> String {
    std::fs::read_to_string(PAGE).unwrap().replace("\r\n", "\n")
}

/// Help text for a cell of a table: one line, with what Markdown would take
/// for HTML or the end of the cell escaped.
fn cell(help: Option<&clap::builder::StyledStr>) -> String {
    let help = help.map(|h| h.to_string()).unwrap_or_default();
    let line = help.split_whitespace().collect::<Vec<_>>().join(" ");
    line.split('`')
        .enumerate()
        .map(|(i, part)| match i % 2 {
            0 => part.replace('<', "\\<"),
            _ => format!("`{part}`"),
        })
        .collect::<String>()
        .replace('|', "\\|")
}

fn options() -> String {
    let mut command = super::Args::command();
    command.build();
    let mut out = String::from("| Option | What it does |\n|---|---|\n");
    for arg in command.get_arguments() {
        if arg.is_hide_set() || arg.get_id() == "help" {
            continue;
        }
        let takes_value = matches!(arg.get_action(), ArgAction::Set | ArgAction::Append);
        let short = arg.get_short().map(|s| format!("-{s}, "));
        let value = arg
            .get_value_names()
            .and_then(|names| names.first())
            .filter(|_| takes_value)
            .map(|name| format!(" <{name}>"));
        let default = arg
            .get_default_values()
            .first()
            .filter(|_| takes_value)
            .map(|d| format!(". Default: `{}`", d.to_string_lossy()));
        out += &format!(
            "| `{}--{}{}` | {}{} |\n",
            short.unwrap_or_default(),
            arg.get_long().expect("the daemon has options only"),
            value.unwrap_or_default(),
            cell(arg.get_long_help().or(arg.get_help())),
            default.unwrap_or_default(),
        );
    }
    out
}

#[test]
fn settings_page_lists_every_option() {
    let page = page();
    let (before, rest) = page.split_once(START).expect("the page has the first mark");
    let (_, after) = rest.split_once(END).expect("the page has the second mark");
    let new = format!("{before}{START}\n\n{}\n{END}{after}", options());
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(PAGE, new).unwrap();
    } else {
        assert!(
            page == new,
            "docs-site/src/content/docs/reference/configuration.md is out of date. Run \
             `UPDATE_DOCS=1 cargo test -p audio-ninja-daemon settings_page` and commit it."
        );
    }
}

/// The first setting of `example` that isn't in `read`.
fn missing(example: &toml::Value, read: &toml::Value, at: &str) -> Option<String> {
    match (example, read) {
        (toml::Value::Table(example), toml::Value::Table(read)) => {
            example.iter().find_map(|(key, value)| {
                let at = format!("{at}/{key}");
                match read.get(key) {
                    Some(read) => missing(value, read, &at),
                    None => Some(at),
                }
            })
        }
        (toml::Value::Array(example), toml::Value::Array(read)) => {
            if example.len() != read.len() {
                return Some(at.to_string());
            }
            let mut pairs = example.iter().zip(read);
            pairs.find_map(|(example, read)| missing(example, read, at))
        }
        _ => None,
    }
}

/// The daemon ignores a setting it doesn't know, so a wrong name in the
/// example would go unnoticed.
#[test]
fn settings_page_shows_a_setup_file_that_the_daemon_reads() {
    let page = page();
    let mut examples = 0;
    for block in page.split("```toml\n").skip(1) {
        let text = block.split("```").next().unwrap();
        let example: toml::Value = toml::from_str(text).unwrap();
        let read: DaemonConfig = toml::from_str(text).unwrap();
        let read = toml::Value::try_from(read).unwrap();
        assert_eq!(missing(&example, &read, ""), None, "not read from:\n{text}");
        examples += 1;
    }
    assert!(examples > 0, "the page has no example");
}

/// `openapi.yaml` names every topic of the live events.
#[test]
fn openapi_has_every_event_topic() {
    let api = include_str!("../openapi.yaml").replace("\r\n", "\n");
    let event = api.split_once("\n    Event:\n").unwrap().1;
    let types = event.split_once("enum: [").unwrap().1;
    let types: Vec<&str> = types.split_once(']').unwrap().0.split(", ").collect();
    for topic in audio_ninja_daemon::events::Topic::ALL {
        assert!(types.contains(&topic.name()), "no {}", topic.name());
    }
}
