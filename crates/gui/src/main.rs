// SPDX-License-Identifier: Apache-2.0

//! The Audio Ninja desktop app: a window with the UI from `ui/`, which talks to
//! the daemon by itself. Only what needs the operating system is here.

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use tauri_plugin_dialog::DialogExt;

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
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![select_file])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
