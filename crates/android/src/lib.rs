// SPDX-License-Identifier: Apache-2.0

//! The Audio Ninja app for Android: the UI from `crates/gui/ui/`, which talks to the daemon by
//! itself. What needs Android is in Kotlin, in `gen/android/app/src/main/java/`.

#![cfg(target_os = "android")]

/// Called when Android opens the app.
#[tauri::mobile_entry_point]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
