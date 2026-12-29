// SPDX-License-Identifier: Apache-2.0

//! Keeps the list of commands in the documentation equal to the commands.
//!
//! After changing a command, write its page again:
//!
//! ```bash
//! UPDATE_DOCS=1 cargo test -p audio-ninja-cli command_line_page
//! ```

use clap::{Arg, ArgAction, Command, CommandFactory};

const PAGE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs-site/src/content/docs/reference/command-line.md"
);
const START: &str = "<!-- From the program, by crates/cli/src/docs.rs -->";
const END: &str = "<!-- By hand from here -->";

/// Help text on one line. `<` outside `code` would be HTML in Markdown.
fn text(help: Option<&clap::builder::StyledStr>) -> String {
    let help = help.map(|h| h.to_string()).unwrap_or_default();
    let one_line = |p: &str| p.split_whitespace().collect::<Vec<_>>().join(" ");
    let paragraphs: Vec<String> = help.split("\n\n").map(one_line).collect();
    paragraphs
        .join(". ")
        .split('`')
        .enumerate()
        .map(|(i, part)| match i % 2 {
            0 => part.replace('<', "\\<"),
            _ => format!("`{part}`"),
        })
        .collect()
}

/// `<FILE>`, `[FILE]`, `--mix <ID>` or `-w, --watch`.
fn name(arg: &Arg) -> String {
    let value = arg
        .get_value_names()
        .and_then(|names| names.first())
        .map(|n| n.to_string())
        .unwrap_or_else(|| arg.get_id().to_string().to_uppercase());
    let takes_value = matches!(arg.get_action(), ArgAction::Set | ArgAction::Append);
    let several = match arg.get_num_args() {
        Some(n) if n.max_values() > 1 => "...",
        _ => "",
    };
    match arg.get_long() {
        None if arg.is_required_set() => format!("<{value}>{several}"),
        None => format!("[{value}]{several}"),
        Some(long) => {
            let short = arg.get_short().map(|s| format!("-{s}, "));
            let value = takes_value.then(|| format!(" <{value}>"));
            format!(
                "{}--{long}{}",
                short.unwrap_or_default(),
                value.unwrap_or_default()
            )
        }
    }
}

fn describe(arg: &Arg) -> String {
    let mut parts = vec![text(arg.get_long_help().or(arg.get_help()))];
    let takes_value = matches!(arg.get_action(), ArgAction::Set | ArgAction::Append);
    let values: Vec<String> = arg
        .get_possible_values()
        .iter()
        .map(|v| format!("`{}`", v.get_name()))
        .collect();
    if takes_value && !values.is_empty() {
        parts.push(format!("One of {}", values.join(", ")));
    }
    if let Some(default) = arg.get_default_values().first().filter(|_| takes_value) {
        if !default.is_empty() {
            parts.push(format!("Default: `{}`", default.to_string_lossy()));
        }
    }
    if let Some(env) = arg.get_env() {
        parts.push(format!("Also read from `{}`", env.to_string_lossy()));
    }
    parts.retain(|p| !p.is_empty());
    parts.join(". ")
}

fn arguments(command: &Command, indent: &str) -> String {
    command
        .get_arguments()
        .filter(|a| !a.is_hide_set() && !["help", "version"].contains(&a.get_id().as_str()))
        .map(|a| match describe(a).as_str() {
            // The command's own line shows it already.
            "" if a.is_positional() => String::new(),
            "" => format!("{indent}- `{}`\n", name(a)),
            what => format!("{indent}- `{}`: {what}\n", name(a)),
        })
        .collect()
}

/// A command as an item of a list.
fn item(path: &str, command: &Command) -> String {
    let positional: String = command
        .get_positionals()
        .map(|a| format!(" {}", name(a)))
        .collect();
    let about = text(command.get_long_about().or(command.get_about()));
    format!(
        "- **`{path}{positional}`**: {about}\n{}",
        arguments(command, "  ")
    )
}

fn commands() -> String {
    let mut root = super::Args::command();
    root.build();
    let mut out = format!("These go before the command:\n\n{}", arguments(&root, ""));
    for command in root.get_subcommands().filter(|c| c.get_name() != "help") {
        let path = command.get_name();
        out += &format!("\n### {path}\n\n");
        if command.has_subcommands() {
            out += &format!("{}.\n\n", text(command.get_about()).trim_end_matches('.'));
            for sub in command.get_subcommands().filter(|c| c.get_name() != "help") {
                assert!(!sub.has_subcommands(), "docs.rs lists two levels only");
                out += &item(&format!("{path} {}", sub.get_name()), sub);
            }
        } else {
            out += &item(path, command);
        }
    }
    out
}

#[test]
fn command_line_page_lists_every_command() {
    let page = std::fs::read_to_string(PAGE).unwrap().replace("\r\n", "\n");
    let (before, rest) = page.split_once(START).expect("the page has the first mark");
    let (_, after) = rest.split_once(END).expect("the page has the second mark");
    let new = format!(
        "{before}{START}\n<!-- markdownlint-disable MD013 -->\n\n{}\n\
         <!-- markdownlint-enable MD013 -->\n{END}{after}",
        commands()
    );
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(PAGE, new).unwrap();
    } else {
        assert!(
            page == new,
            "docs-site/src/content/docs/reference/command-line.md is out of date. Run \
             `UPDATE_DOCS=1 cargo test -p audio-ninja-cli command_line_page` and commit it."
        );
    }
}
