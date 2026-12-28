// SPDX-License-Identifier: Apache-2.0

//! Builds the vendored libiamf, oar, Opus and libFLAC with CMake and links
//! them statically. See `native/CMakeLists.txt` and `VENDORED.md`.

use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let native = manifest_dir.join("native");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=native/CMakeLists.txt");
    println!("cargo:rerun-if-changed=vendor");

    // Always build the C code optimised, with the release C runtime. A Debug
    // build on MSVC would link the debug CRT (/MDd), which Rust binaries do
    // not use, and the decoder is far too slow unoptimised anyway.
    let dst = cmake::Config::new(&native)
        .profile("Release")
        .define("CMAKE_POLICY_VERSION_MINIMUM", "3.5")
        .build();

    println!(
        "cargo:rustc-link-search=native={}",
        dst.join("lib").display()
    );
    // Order matters for single-pass linkers: dependents before dependencies.
    for lib in ["iamf", "oar", "opus", "FLAC"] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        println!("cargo:rustc-link-lib=m");
    }

    // Let dependents (`links = "iamf"`) find the headers: DEP_IAMF_INCLUDE.
    println!(
        "cargo:include={}",
        manifest_dir.join("vendor/libiamf/include").display()
    );
}
