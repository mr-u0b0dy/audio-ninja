// SPDX-License-Identifier: Apache-2.0

//! The Audio Ninja desktop app: a window with the UI from `ui/`, which talks to
//! the daemon by itself. Only what needs the operating system is here.

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod background;
mod website;

use std::path::Path;

use tauri_plugin_dialog::DialogExt;

/// The app's ID until December 2026.
const OLD_ID: &str = "com.audio-ninja.app";

/// The window's folder has the app's ID as its name. It holds the theme and the daemon
/// that was chosen, so take it along from the old ID.
fn keep_old_data(data: &Path, id: &str) -> std::io::Result<()> {
    let (old, new) = (data.join(OLD_ID), data.join(id));
    if old.is_dir() && !new.exists() {
        std::fs::rename(old, new)?;
    }
    Ok(())
}

/// The system's file dialog; the path someone picks, or `None`.
#[tauri::command]
async fn select_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter(
            "Audio Files",
            &[
                "wav", "flac", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "iamf",
            ],
        )
        .add_filter("All Files", &["*"])
        .set_title("Select Audio File")
        .pick_file(move |file| {
            let _ = tx.send(file);
        });

    let file = rx.await.map_err(|e| e.to_string())?;
    file.map(|f| {
        f.into_path()
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|e| e.to_string())
    })
    .transpose()
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--start-daemon") {
        if let Err(e) = background::start_daemon() {
            eprintln!("could not start the daemon: {e}");
            std::process::exit(1);
        }
        return;
    }
    let context = tauri::generate_context!();
    // Before the window opens, which makes the new folder.
    if let Some(data) = dirs::data_local_dir() {
        if let Err(e) = keep_old_data(&data, &context.config().identifier) {
            eprintln!("could not take over the app's settings from {OLD_ID}: {e}");
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            select_file,
            website::open_release_page
        ])
        .run(context)
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_old_data_moves_once() {
        let data = tempfile::tempdir().unwrap();
        let (old, new) = (data.path().join(OLD_ID), data.path().join("new.id"));
        keep_old_data(data.path(), "new.id").unwrap();
        assert!(!new.exists(), "nothing to move");

        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("theme"), "dark").unwrap();
        keep_old_data(data.path(), "new.id").unwrap();
        assert_eq!(std::fs::read_to_string(new.join("theme")).unwrap(), "dark");
        assert!(!old.exists());

        // An old version was used again: what the new one has stays.
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("theme"), "light").unwrap();
        keep_old_data(data.path(), "new.id").unwrap();
        assert_eq!(std::fs::read_to_string(new.join("theme")).unwrap(), "dark");
    }
}
