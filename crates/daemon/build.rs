// SPDX-License-Identifier: Apache-2.0

//! Puts the app's built UI (`crates/gui/ui/dist/`) into the daemon, which
//! serves it at `/` (`src/ui.rs`). `make ui` builds it and needs Node; without
//! it the daemon still compiles and serves a page that says what is missing.

use std::fmt::Write;
use std::path::{Path, PathBuf};

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dist = root.join("../gui/ui/dist");
    // Cargo looks for changes in a folder, but only if it is there: a missing one
    // would run this script, and compile the daemon again, on every build.
    let _ = std::fs::create_dir_all(&dist);
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", dist.display());

    let mut files = Vec::new();
    // Not `index.html`: `crates/gui/build.rs` puts a stand-in there.
    if dist.join("assets").is_dir() {
        collect(&dist, "", &mut files);
        files.sort();
    } else {
        println!("cargo:warning=the app isn't built, so the daemon won't serve it: run `make ui`");
    }

    let mut code = String::from("&[\n");
    for (name, path) in &files {
        writeln!(code, "    ({name:?}, include_bytes!({path:?})),").expect("write to a string");
    }
    code.push(']');
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("ui_files.rs"), code).expect("write ui_files.rs");
}

/// Every file under `dir`, named by its path from `dist` with `/` between parts.
fn collect(dir: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(dir).expect("read crates/gui/ui/dist") {
        let entry = entry.expect("read crates/gui/ui/dist");
        let name = entry.file_name();
        let name = format!("{prefix}{}", name.to_str().expect("a UTF-8 file name"));
        if entry.file_type().expect("file type").is_dir() {
            collect(&entry.path(), &format!("{name}/"), files);
        } else {
            files.push((name, entry.path()));
        }
    }
}
