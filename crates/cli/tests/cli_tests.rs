// SPDX-License-Identifier: Apache-2.0

//! Integration tests for CLI commands

use std::process::Command;

/// Helper to run the CLI that cargo built for these tests (`cargo run` would
/// build it a second time when the tests use other features)
fn run_cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_audio-ninja"))
        .args(args)
        .output()
        .expect("Failed to execute CLI")
}

#[test]
fn test_cli_help() {
    let output = run_cli(&["--help"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Audio Ninja command-line interface"));
    assert!(stdout.contains("status"));
    assert!(stdout.contains("info"));
    assert!(stdout.contains("speaker"));
    assert!(stdout.contains("layout"));
    assert!(stdout.contains("transport"));
    assert!(stdout.contains("calibration"));
    assert!(stdout.contains("stats"));
}

#[test]
fn test_cli_version() {
    let output = run_cli(&["--version"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("audio-ninja"));
}

#[test]
fn test_speaker_help() {
    let output = run_cli(&["speaker", "--help"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Speaker management"));
    assert!(stdout.contains("list"));
    assert!(stdout.contains("discover"));
    assert!(stdout.contains("get"));
    assert!(stdout.contains("remove"));
    assert!(stdout.contains("stats"));
}

/// Speakers join the daemon by themselves, so there is no search to start
/// and no daemon to ask.
#[test]
fn test_speaker_discover_says_how_speakers_join() {
    let output = run_cli(&["--daemon", "http://127.0.0.1:1", "speaker", "discover"]);

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stdout.contains("join by themselves"), "{stdout}");
    assert!(stdout.contains("audio-ninja speaker list"), "{stdout}");
}

#[test]
fn test_layout_help() {
    let output = run_cli(&["layout", "--help"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Layout configuration"));
    assert!(stdout.contains("get"));
    assert!(stdout.contains("set"));
}

#[test]
fn test_transport_help() {
    let output = run_cli(&["transport", "--help"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Transport control"));
    assert!(stdout.contains("play"));
    assert!(stdout.contains("pause"));
    assert!(stdout.contains("stop"));
    assert!(stdout.contains("status"));
}

#[test]
fn test_calibration_help() {
    let output = run_cli(&["calibration", "--help"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Calibration"));
    assert!(stdout.contains("start"));
    assert!(stdout.contains("status"));
    assert!(stdout.contains("apply"));
}

#[test]
fn test_daemon_url_flag() {
    // Test with non-existent daemon - should fail to connect but parse args correctly
    let output = run_cli(&["--daemon", "http://localhost:9999", "status"]);

    // Should fail because daemon isn't running
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Error should be about connection, not argument parsing
    assert!(stderr.contains("Failed to send request") || stderr.contains("connect"));
}

#[test]
fn test_invalid_command() {
    let output = run_cli(&["invalid-command"]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unrecognized subcommand") || stderr.contains("error"));
}

#[test]
fn test_speaker_get_requires_id() {
    let output = run_cli(&["speaker", "get"]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("required") || stderr.contains("argument"));
}

#[test]
fn test_layout_set_requires_preset() {
    let output = run_cli(&["layout", "set"]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("required") || stderr.contains("argument"));
}

/// The daemon has another working folder: it gets the full path.
#[test]
fn test_load_file_sends_the_full_path() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("song.wav"), b"").unwrap();
    let sent_for = |path: &str| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let daemon = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let (mut request, mut buf) = (Vec::new(), [0u8; 4096]);
            while !request.ends_with(b"}") {
                let n = sock.read(&mut buf).unwrap();
                assert!(n > 0, "the request was cut short");
                request.extend_from_slice(&buf[..n]);
            }
            sock.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}")
                .unwrap();
            let request = String::from_utf8(request).unwrap();
            let (_, body) = request.split_once("\r\n\r\n").unwrap();
            let body: serde_json::Value = serde_json::from_str(body).unwrap();
            body["file_path"].as_str().unwrap().to_string()
        });
        let output = Command::new(env!("CARGO_BIN_EXE_audio-ninja"))
            .args(["--daemon", &base, "transport", "load-file", path])
            .current_dir(dir.path())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        std::path::PathBuf::from(daemon.join().unwrap())
    };
    let full = sent_for("song.wav");
    assert!(full.is_absolute(), "{full:?}");
    assert_eq!(
        full.canonicalize().unwrap(),
        dir.path().join("song.wav").canonicalize().unwrap()
    );
    // Not on this computer: the daemon may be on another one.
    for other in ["elsewhere/song.wav", "/music/song.wav"] {
        assert_eq!(sent_for(other), std::path::Path::new(other));
    }
}

/// The writing end of a pipe that nobody reads any more, as after
/// `audio-ninja layout presets | head`.
fn unread_pipe() -> std::io::PipeWriter {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    writer
}

#[test]
fn test_closed_output_ends_the_command_without_a_panic() {
    let output = Command::new(env!("CARGO_BIN_EXE_audio-ninja"))
        .args(["speaker", "discover"])
        .stdout(unread_pipe())
        .output()
        .expect("Failed to execute CLI");

    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    // What a shell shows for a command that SIGPIPE ended.
    assert_eq!(output.status.code(), Some(141));
}

/// Notes on the error output are extra: without a reader the command goes on.
#[test]
fn test_closed_error_output_does_not_stop_the_command() {
    use std::io::{Read, Write};
    let daemon = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", daemon.local_addr().unwrap());
    let answer = std::thread::spawn(move || {
        let (mut stream, _) = daemon.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        let body = r#"{"token":"new-one","saved":true}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });

    let output = Command::new(env!("CARGO_BIN_EXE_audio-ninja"))
        .args(["--daemon", &url, "--token", "old-one", "token", "rotate"])
        .stdout(std::process::Stdio::piped())
        .stderr(unread_pipe())
        .spawn()
        .and_then(|child| child.wait_with_output())
        .expect("Failed to execute CLI");

    answer.join().unwrap();
    assert!(output.status.success(), "{:?}", output.status);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "new-one\n");
}

/// A small system may have no certificates. The daemon doesn't need them.
#[test]
fn test_works_without_certificates() {
    let output = Command::new(env!("CARGO_BIN_EXE_audio-ninja"))
        // Nothing listens there.
        .args(["--daemon", "http://127.0.0.1:1", "status"])
        .env("SSL_CERT_FILE", "/nonexistent")
        .env("SSL_CERT_DIR", "/nonexistent")
        .output()
        .expect("Failed to execute CLI");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}
