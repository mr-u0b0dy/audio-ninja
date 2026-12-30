// SPDX-License-Identifier: Apache-2.0

//! Opens the page of a release in the system's browser. The window itself shows only
//! the app.

use std::process::{Command, Stdio};

const RELEASES: &str = "https://github.com/mr-u0b0dy/audio-ninja/releases";

/// The address may come from a daemon on another computer, so nothing but a page of our
/// releases is opened.
fn is_release_page(url: &str) -> bool {
    url.strip_prefix(RELEASES).is_some_and(|rest| {
        (rest.is_empty() || rest.starts_with('/'))
            && !rest.contains("..")
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/.-+".contains(c))
    })
}

fn browser(url: &str) -> Command {
    let (program, first): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let mut command = Command::new(program);
    command.args(first).arg(url);
    command
}

#[tauri::command]
pub fn open_release_page(url: &str) -> Result<(), String> {
    if !is_release_page(url) {
        return Err("that isn't a page of an Audio Ninja release".into());
    }
    let mut started = browser(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // It may stay until the browser is closed.
    std::thread::spawn(move || started.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_opens_only_pages_of_releases() {
        for good in ["", "/tag/v0.3.0", "/tag/v0.3.0-rc.1+1"] {
            assert!(is_release_page(&format!("{RELEASES}{good}")), "{good}");
        }
        for bad in [
            "file:///etc/passwd",
            "https://example.com/",
            "https://github.com/mr-u0b0dy/audio-ninja/releases.evil",
            "https://github.com/mr-u0b0dy/audio-ninja/releases/x y",
            "https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v1&calc",
            "https://github.com/mr-u0b0dy/audio-ninja/releases/%2e%2e",
            "https://github.com/mr-u0b0dy/audio-ninja/releases/../../other",
        ] {
            assert!(!is_release_page(bad), "{bad}");
        }
    }
}
