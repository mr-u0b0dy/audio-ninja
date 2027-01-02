// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::Once;
use std::thread::sleep;
use std::time::{Duration, Instant};

fn pick_free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

/// Whether an HTTP server answers on the port. An accepted connection is not
/// enough: about one run in thirty, a port accepted one before the daemon had
/// bound it (probably a process that another test was starting still held a
/// copy of `pick_free_port`'s listener).
fn answers_http(host: &str, port: u16) -> bool {
    let probe = || -> std::io::Result<bool> {
        let mut stream = TcpStream::connect((host, port))?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        write!(stream, "GET /api/v1/status HTTP/1.0\r\n\r\n")?;
        let mut start = [0u8; 5];
        stream.read_exact(&mut start)?;
        Ok(&start == b"HTTP/")
    };
    probe().unwrap_or(false)
}

/// A port that accepts connections but never answers is not a daemon.
#[test]
fn test_silent_listener_is_not_a_daemon() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(!answers_http("127.0.0.1", port));
}

fn wait_for_port(host: &str, port: u16, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if answers_http(host, port) {
            return;
        }
        sleep(Duration::from_millis(100));
    }
    panic!(
        "daemon did not start on {}:{} within {:?}",
        host, port, timeout
    );
}

fn spawn_daemon(port: u16) -> Child {
    // Never touch the user's setup file.
    spawn_daemon_with(port, &["--no-config"])
}

/// Builds the daemon once, before anything waits for it to start. `cargo test
/// --workspace` builds it with other features than `cargo run -p` does, so on a
/// fresh clone the first start would compile for longer than the tests wait.
fn build_daemon() {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        let status = Command::new("cargo")
            .args(["build", "-p", "audio-ninja-daemon"])
            .status()
            .expect("run cargo build");
        assert!(status.success(), "the daemon doesn't build");
    });
}

fn spawn_daemon_with(port: u16, setup: &[&str]) -> Child {
    build_daemon();
    let child = Command::new("cargo")
        .args([
            "run",
            "-p",
            "audio-ninja-daemon",
            "--",
            "--bind",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            // Never play through a device.
            "--output",
            "null",
        ])
        .args(setup)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");

    // Wait until the daemon answers
    wait_for_port("127.0.0.1", port, Duration::from_secs(60));
    child
}

fn run_cli(args: &[&str]) -> String {
    let output = Command::new("cargo")
        .args(["run", "-p", "audio-ninja-cli", "--"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run cli");

    if !output.status.success() {
        let mut stderr = String::new();
        stderr.push_str(&String::from_utf8_lossy(&output.stderr));
        panic!("CLI failed: {}", stderr);
    }

    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn e2e_status_and_info() {
    let port = pick_free_port();
    let mut daemon = spawn_daemon(port);
    let base = format!("http://127.0.0.1:{}", port);

    let status = run_cli(&["--daemon", &base, "status"]);
    assert!(status.contains("\"status\""));

    let info = run_cli(&["--daemon", &base, "info"]);
    assert!(info.contains("features"));

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_transport_flow() {
    let port = pick_free_port();
    let mut daemon = spawn_daemon(port);
    let base = format!("http://127.0.0.1:{}", port);

    // A short file to play, written by the CLI itself.
    let wav = std::env::temp_dir().join(format!("audio-ninja-e2e-{port}.wav"));
    let wav_path = wav.to_str().unwrap();
    run_cli(&[
        "measure-sync",
        "generate",
        wav_path,
        "--channels",
        "2",
        "--rounds",
        "2",
    ]);
    run_cli(&["--daemon", &base, "transport", "load-file", wav_path]);
    run_cli(&["--daemon", &base, "transport", "play"]);
    let s1 = run_cli(&["--daemon", &base, "transport", "status"]);
    assert!(s1.contains("\"Playing\""));

    run_cli(&["--daemon", &base, "transport", "pause"]);
    let s2 = run_cli(&["--daemon", &base, "transport", "status"]);
    assert!(s2.contains("\"Paused\""));

    run_cli(&["--daemon", &base, "transport", "stop"]);
    let s3 = run_cli(&["--daemon", &base, "transport", "status"]);
    assert!(s3.contains("\"Stopped\""));
    let _ = std::fs::remove_file(&wav);

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_layout_set_get() {
    let port = pick_free_port();
    let mut daemon = spawn_daemon(port);
    let base = format!("http://127.0.0.1:{}", port);

    run_cli(&["--daemon", &base, "layout", "set", "stereo"]);
    let layout = run_cli(&["--daemon", &base, "layout", "get"]);
    assert!(layout.contains("stereo") || layout.contains("speakers"));

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_saved_layouts() {
    let port = pick_free_port();
    let mut daemon = spawn_daemon(port);
    let base = format!("http://127.0.0.1:{}", port);
    let cli = |args: &[&str]| {
        let mut all = vec!["--daemon", base.as_str(), "layout"];
        all.extend_from_slice(args);
        run_cli(&all)
    };
    let file = std::env::temp_dir().join(format!("audio-ninja-e2e-{port}.layout.json"));
    let path = file.to_str().unwrap();

    let presets = cli(&["presets"]);
    assert!(presets.contains("Home theatre extras"), "{presets}");
    assert!(presets.contains("13.1-height"), "{presets}");

    cli(&["set", "stereo"]);
    cli(&["save", "Desk"]);
    cli(&["new", "5.1", "Living room"]);
    let used = cli(&["use", "living room"]);
    assert!(used.contains("Living room"), "{used}");
    cli(&["export", "desk", path]);
    let imported = cli(&["import", path]);
    assert!(imported.contains("desk-2"), "{imported}");
    cli(&["rename", "desk-2", "Attic"]);
    cli(&["delete", "desk"]);
    let list = cli(&["list"]);
    assert!(list.contains("* living-room"), "{list}");
    assert!(list.contains("Attic") && !list.contains("Desk"), "{list}");
    let again = cli(&["export", "attic", "-"]);
    let exported = std::fs::read_to_string(&file).unwrap();
    assert_eq!(again.replace("Attic", "Desk"), exported);
    let _ = std::fs::remove_file(&file);

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_library_and_upload() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("An Album");
    std::fs::create_dir(&music).unwrap();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures");
    std::fs::copy(fixtures.join("tagged.flac"), music.join("1.flac")).unwrap();
    let config = dir.path().join("daemon.toml");

    let port = pick_free_port();
    let mut daemon = spawn_daemon_with(port, &["--config", config.to_str().unwrap()]);
    let base = format!("http://127.0.0.1:{}", port);
    let cli = |args: &[&str]| {
        let mut all = vec!["--daemon", base.as_str(), "library"];
        all.extend_from_slice(args);
        run_cli(&all)
    };
    let added = cli(&["add", music.to_str().unwrap()]);
    assert!(added.contains("(an-album)"), "{added}");
    let list = cli(&["list", "an-album"]);
    assert!(list.contains("an-album/1.flac"), "{list}");
    assert!(list.contains("Low Water | The Lowlands"), "{list}");

    let found = cli(&["search", "low", "wat"]);
    assert!(found.contains("an-album/1.flac"), "{found}");
    assert!(cli(&["search", "nothing"]).contains("Nothing found"));
    assert!(cli(&["artists"]).contains("The Lowlands | 1 album | 1 track"));
    let albums = cli(&["albums"]);
    assert!(
        albums.contains("Tidal Lines | The Lowlands | 1 track"),
        "{albums}"
    );
    let album = albums.lines().next().unwrap();
    assert!(cli(&["list", album]).contains("an-album/1.flac"));
    assert!(cli(&["queue", album]).contains("Queued \"Low Water\""));

    let file = fixtures.join("tagged.mp3");
    let sent = cli(&["upload", file.to_str().unwrap(), "--queue"]);
    assert!(sent.contains("Uploaded uploads/tagged.mp3"), "{sent}");
    assert!(sent.contains("Queued"), "{sent}");
    let settings = cli(&["uploads", "--keep-days", "0"]);
    assert!(settings.contains("Uploads: 1 files"), "{settings}");
    assert!(settings.contains("no room"), "{settings}");
    cli(&["remove", "an-album"]);
    assert!(music.join("1.flac").exists());

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_queue_and_playlists() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("An Album");
    std::fs::create_dir(&music).unwrap();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures");
    for name in ["1.flac", "2.flac"] {
        std::fs::copy(fixtures.join("tagged.flac"), music.join(name)).unwrap();
    }
    let config = dir.path().join("daemon.toml");

    let port = pick_free_port();
    let mut daemon = spawn_daemon_with(port, &["--config", config.to_str().unwrap()]);
    let base = format!("http://127.0.0.1:{}", port);
    let cli = |args: &[&str]| run_cli(&[&["--daemon", base.as_str()], args].concat());
    cli(&["library", "add", music.to_str().unwrap()]);
    cli(&["library", "queue", "an-album"]);
    assert!(cli(&["queue", "shuffle", "on"]).contains("on"));
    cli(&["queue", "repeat", "all"]);
    let list = cli(&["queue", "list"]);
    assert!(list.contains("2  Low Water"), "{list}");
    assert!(list.contains("Shuffle: on, repeat: all"), "{list}");

    let saved = cli(&["playlist", "save", "Road trip"]);
    assert!(saved.contains("with 2 tracks"), "{saved}");
    let added = cli(&["playlist", "add", "road trip", "an-album/1.flac"]);
    assert!(added.contains("Added 1 track"), "{added}");
    cli(&["playlist", "add", "road trip", "https://radio.example/live"]);
    cli(&["playlist", "remove", "road trip", "1"]);
    let shown = cli(&["playlist", "show", "Road trip"]);
    assert!(shown.contains("3  https://radio.example/live"), "{shown}");
    cli(&["playlist", "rename", "road trip", "Long road"]);
    assert!(cli(&["playlist", "list"]).contains("Long road"));
    cli(&["queue", "clear"]);
    assert!(cli(&["queue", "list"]).contains("empty"));
    cli(&["playlist", "remove", "road-trip", "3"]);
    let playing = cli(&["playlist", "play", "road-trip"]);
    assert!(playing.contains("Playing \"Low Water\""), "{playing}");
    assert!(cli(&["queue", "next"]).contains("Playing"));
    cli(&["playlist", "queue", "road-trip"]);
    assert!(cli(&["queue", "list"]).contains("4  Low Water"));
    cli(&["playlist", "delete", "road-trip"]);
    assert!(cli(&["playlist", "list"]).contains("No playlists"));

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_speakers_discover_and_list() {
    let port = pick_free_port();
    let mut daemon = spawn_daemon(port);
    let base = format!("http://127.0.0.1:{}", port);

    // Discovery may be a no-op in tests; ensure it returns successfully
    run_cli(&["--daemon", &base, "speaker", "discover"]);
    let list = run_cli(&["--daemon", &base, "speaker", "list"]);
    // Output is JSON array; may be empty
    assert!(list.trim_start().starts_with("[") || list.contains("speakers"));

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_stats() {
    let port = pick_free_port();
    let mut daemon = spawn_daemon(port);
    let base = format!("http://127.0.0.1:{}", port);

    let stats = run_cli(&["--daemon", &base, "stats"]);
    assert!(stats.contains("uptime") || stats.contains("transport_state"));

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn e2e_setup_commands() {
    let port = pick_free_port();
    let mut daemon = spawn_daemon(port);
    let base = format!("http://127.0.0.1:{}", port);
    let cli = |args: &[&str]| {
        let mut all = vec!["--daemon", base.as_str()];
        all.extend_from_slice(args);
        run_cli(&all)
    };

    let sinks = cli(&["sinks", "list"]);
    assert!(sinks.contains("null:8"), "{sinks}");

    cli(&["layout", "set", "stereo"]);
    let routing = cli(&[
        "routing",
        "set",
        "FL=null:8@0,trim=-3",
        "FR=null:8@1,delay=2.5",
    ]);
    assert!(routing.contains("Mode: manual"), "{routing}");
    assert!(routing.contains("-3.0"), "{routing}");
    assert!(routing.contains("2.50"), "{routing}");
    assert!(cli(&["routing", "auto"]).contains("auto"));

    let processing = cli(&["processing", "set", "--drc", "music", "--loudness", "-18"]);
    assert!(processing.contains("DRC:       music"), "{processing}");
    assert!(processing.contains("-18 LUFS"), "{processing}");
    let processing = cli(&["processing", "off"]);
    assert!(processing.contains("DRC:       off"), "{processing}");

    let tone = cli(&["tone", "set", "--bass", "4", "--band", "1k=-2.5,62=3"]);
    assert!(tone.contains("Bass:       +4 dB"), "{tone}");
    assert!(tone.contains("  1 kHz     -2.5 dB"), "{tone}");
    assert!(cli(&["tone", "off"]).contains("off"));
    let processing = cli(&["processing", "set", "--drc", "off"]);
    assert!(processing.contains("Tone:      off"), "{processing}");
    let tone = cli(&["tone", "on"]);
    assert!(tone.contains("Bass:       +4 dB"), "{tone}");
    assert!(tone.contains("  62 Hz     +3 dB"), "{tone}");
    assert!(cli(&["tone", "flat"]).contains("Equalizer:  flat"));

    assert!(cli(&["config"]).contains("not saved"));
    assert!(cli(&["levels"]).contains("nothing is playing") || cli(&["levels"]).contains("peak"));
    assert!(cli(&["latency"]).contains("No sink") || cli(&["latency"]).contains("ms"));

    let _ = daemon.kill();
    let _ = daemon.wait();
}

/// Run the CLI, returning (success, stdout, stderr).
fn try_cli(args: &[&str]) -> (bool, String, String) {
    let output = Command::new("cargo")
        .args(["run", "-p", "audio-ninja-cli", "--"])
        .args(args)
        .env_remove("AUDIO_NINJA_TOKEN")
        .output()
        .expect("run cli");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

/// Over real TCP: a daemon that asks this computer for the token too
/// refuses the CLI without it, accepts `--token` and `AUDIO_NINJA_TOKEN`,
/// and `token rotate` retires the old token.
#[test]
fn e2e_api_token() {
    let dir = std::env::temp_dir().join(format!(
        "audio-ninja-e2e-token-{}-{}",
        std::process::id(),
        pick_free_port()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("daemon.toml");
    let token_file = dir.join("api-token");
    let port = pick_free_port();
    build_daemon();
    let mut daemon = Command::new("cargo")
        .args([
            "run",
            "-p",
            "audio-ninja-daemon",
            "--",
            "--bind",
            "127.0.0.1",
        ])
        .args(["--port", &port.to_string(), "--output", "null"])
        .arg("--config")
        .arg(&config)
        .arg("--require-token-for-loopback")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");
    wait_for_port("127.0.0.1", port, Duration::from_secs(60));
    let base = format!("http://127.0.0.1:{}", port);

    let token = std::fs::read_to_string(&token_file)
        .expect("the daemon made a token file")
        .trim()
        .to_string();
    assert_eq!(token.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&token_file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    let (ok, _, stderr) = try_cli(&["--daemon", &base, "status"]);
    assert!(!ok, "status worked without the token");
    assert!(stderr.contains("API token"), "{stderr}");

    let (ok, stdout, stderr) = try_cli(&["--daemon", &base, "--token", &token, "status"]);
    assert!(ok, "{stderr}");
    assert!(stdout.contains("\"status\""), "{stdout}");

    let output = Command::new("cargo")
        .args([
            "run",
            "-p",
            "audio-ninja-cli",
            "--",
            "--daemon",
            &base,
            "info",
        ])
        .env("AUDIO_NINJA_TOKEN", &token)
        .output()
        .unwrap();
    assert!(output.status.success(), "AUDIO_NINJA_TOKEN was not used");

    let file_arg = token_file.to_str().unwrap();
    let (ok, shown, stderr) = try_cli(&["token", "show", "--file", file_arg]);
    assert!(ok, "{stderr}");
    assert_eq!(shown.trim(), token);

    let (ok, rotated, stderr) = try_cli(&["--daemon", &base, "--token", &token, "token", "rotate"]);
    assert!(ok, "{stderr}");
    let new_token = rotated.trim().to_string();
    assert_ne!(new_token, token);
    assert_eq!(
        std::fs::read_to_string(&token_file).unwrap().trim(),
        new_token
    );
    let (ok, _, _) = try_cli(&["--daemon", &base, "--token", &token, "status"]);
    assert!(!ok, "the old token still works");
    let (ok, _, stderr) = try_cli(&["--daemon", &base, "--token", &new_token, "status"]);
    assert!(ok, "{stderr}");

    let _ = daemon.kill();
    let _ = daemon.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The default stays safe: on loopback with no remote access, the daemon
/// makes no token and the CLI needs none.
#[test]
fn e2e_loopback_needs_no_token() {
    let dir = std::env::temp_dir().join(format!(
        "audio-ninja-e2e-notoken-{}-{}",
        std::process::id(),
        pick_free_port()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let port = pick_free_port();
    build_daemon();
    let mut daemon = Command::new("cargo")
        .args(["run", "-p", "audio-ninja-daemon", "--"])
        .args(["--port", &port.to_string(), "--output", "null"])
        .arg("--config")
        .arg(dir.join("daemon.toml"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");
    wait_for_port("127.0.0.1", port, Duration::from_secs(60));
    let base = format!("http://127.0.0.1:{}", port);

    let (ok, _, stderr) = try_cli(&["--daemon", &base, "status"]);
    assert!(ok, "{stderr}");
    assert!(!dir.join("api-token").exists());

    let _ = daemon.kill();
    let _ = daemon.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
