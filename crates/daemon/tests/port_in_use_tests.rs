// SPDX-License-Identifier: Apache-2.0

//! A daemon that can't have its port must not say that it is listening.

use std::net::TcpListener;
use std::process::Command;

#[test]
fn port_in_use_is_an_error_and_never_called_ready() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_audio-ninja-daemon"))
        .args(["--output", "null", "--no-config", "--no-mdns"])
        .args(["--no-dlna-search", "--no-cast-search"])
        .args(["--port", &address.port().to_string()])
        .output()
        .unwrap();

    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success(), "{said}");
    assert!(!said.contains("Listening on"), "{said}");
    assert!(!said.contains("Open the app"), "{said}");
    assert!(
        said.contains(&format!("can't listen on http://{address}")),
        "{said}"
    );
    assert!(said.contains("--port"), "{said}");
}
