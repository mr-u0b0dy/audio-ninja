// SPDX-License-Identifier: Apache-2.0

//! The Audio Ninja app for Android: the UI from `crates/gui/ui/`, which talks to the daemon by
//! itself, and the phone as a speaker ([`speaker`]). What needs Android is in Kotlin, in
//! `gen/android/app/src/main/java/`.

pub mod speaker;

#[cfg(target_os = "android")]
mod kotlin;

/// Called when Android opens the app.
#[cfg(target_os = "android")]
#[tauri::mobile_entry_point]
pub fn run() {
    // Android's log has what the app writes to its output.
    let _ = tracing_subscriber::fmt()
        .with_env_filter("info")
        .with_ansi(false)
        .without_time()
        .try_init();
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
