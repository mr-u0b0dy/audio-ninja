// SPDX-License-Identifier: Apache-2.0

use std::path::Path;

fn main() {
    // Tauri embeds `ui/dist/` (tauri.conf.json `frontendDist`) and refuses to
    // compile when it's missing. `make dev`, `make ui` and `tauri build` build
    // it; a plain `cargo build` on a fresh clone gets a placeholder page instead,
    // so clippy and tests still compile the crate.
    let dist = Path::new("ui/dist");
    if !dist.join("index.html").exists() {
        println!("cargo:warning=crates/gui/ui/dist is missing: run `make ui` for the app");
        std::fs::create_dir_all(dist).expect("create ui/dist");
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><title>Audio Ninja</title>\
             <p>The app's UI isn't built. Run <code>make ui</code>, then rebuild.</p>\n",
        )
        .expect("write ui/dist/index.html");
    }
    println!("cargo:rerun-if-changed=ui/dist/index.html");
    tauri_build::build();
}
