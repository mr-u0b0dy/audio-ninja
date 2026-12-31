// SPDX-License-Identifier: Apache-2.0

fn main() {
    // On other systems the crate is empty, so that `cargo build --workspace` still works.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        tauri_build::build();
    }
}
