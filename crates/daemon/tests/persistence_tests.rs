// SPDX-License-Identifier: Apache-2.0

//! The setup file: saved on change over HTTP, restored by a new daemon.

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::{ConfigStore, DaemonConfig};
use audio_ninja_daemon::{api, ears, AppState, OutputKind};

fn app(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/config", get(api::get_config))
        .route("/api/v1/layout", get(api::get_layout).post(api::set_layout))
        .route("/api/v1/sinks/default", post(api::set_default_sink))
        .route(
            "/api/v1/routing",
            get(api::get_routing).post(api::set_routing),
        )
        .route(
            "/api/v1/processing",
            get(api::get_processing).post(api::set_processing),
        )
        .route("/api/v1/processing/ears", ears::route())
        .with_state(state)
}

async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(serde_json::to_vec(&v).unwrap())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn restored(path: &std::path::Path) -> (AppState, Router) {
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(path));
    state.restore().await;
    (state.clone(), app(state))
}

fn routes_51() -> Value {
    json!({"routes": [
        {"speaker_id": "FL", "sink_id": "null:8", "channel": 0, "trim_db": -2.5, "delay_ms": 1.5},
        {"speaker_id": "FR", "sink_id": "null:8", "channel": 1},
        {"speaker_id": "C", "sink_id": "null:8", "channel": 2},
        {"speaker_id": "LFE", "sink_id": "null:8", "channel": 3},
        {"speaker_id": "SL", "sink_id": "null:8", "channel": 4},
        {"speaker_id": "SR", "sink_id": "null:8", "channel": 5}
    ]})
}

#[tokio::test]
async fn test_setup_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");

    {
        let (_, app) = restored(&path).await;
        assert!(!path.exists(), "nothing is written before a change");
        let ok = |(code, body): (StatusCode, Value)| assert_eq!(code, StatusCode::OK, "{body}");
        ok(send(
            &app,
            "POST",
            "/api/v1/layout",
            Some(json!({"preset": "5.1"})),
        )
        .await);
        ok(send(&app, "POST", "/api/v1/routing", Some(routes_51())).await);
        ok(send(
            &app,
            "POST",
            "/api/v1/sinks/default",
            Some(json!({"sink_id": "null:8"})),
        )
        .await);
        ok(send(
            &app,
            "POST",
            "/api/v1/processing",
            Some(
                json!({"drc": "music", "headroom_db": 2.0, "binaural": false,
                "tone": {"enabled": false, "bass_db": 4.5}}),
            ),
        )
        .await);
    }

    // The file is plain TOML a person can read.
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("default_sink = \"null:8\""), "{text}");
    assert!(text.contains("[[routes]]"), "{text}");

    let (_, app) = restored(&path).await;
    let (_, routing) = send(&app, "GET", "/api/v1/routing", None).await;
    assert_eq!(routing["mode"], "manual");
    assert_eq!(routing["routes"].as_array().unwrap().len(), 6);
    assert_eq!(routing["routes"][0]["trim_db"], -2.5);
    assert_eq!(routing["routes"][0]["delay_ms"], 1.5);
    assert_eq!(routing["default_sink"], "null:8");
    assert_eq!(
        routing["speakers"],
        json!(["FL", "FR", "C", "LFE", "SL", "SR"])
    );

    let (_, layout) = send(&app, "GET", "/api/v1/layout", None).await;
    assert_eq!(layout["speakers"].as_array().unwrap().len(), 6);

    let (_, processing) = send(&app, "GET", "/api/v1/processing", None).await;
    assert_eq!(processing["drc"], "music");
    assert_eq!(processing["headroom_db"], 2.0);
    assert_eq!(processing["tone"]["enabled"], false);
    assert_eq!(processing["tone"]["bass_db"], 4.5);

    let (_, config) = send(&app, "GET", "/api/v1/config", None).await;
    assert_eq!(config["persistent"], true);
    assert_eq!(config["warnings"], json!([]));
    assert_eq!(config["path"], path.display().to_string());
}

async fn send_file(app: &Router, name: &str, file: Vec<u8>) -> (StatusCode, Value) {
    let req = Request::post(format!("/api/v1/processing/ears?name={name}"))
        .header("content-type", "application/octet-stream")
        .body(Body::from(file))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX);
    let body = serde_json::from_slice(&bytes.await.unwrap()).unwrap_or(Value::Null);
    (status, body)
}

/// Ears of one's own: loaded from a SOFA file, used at once, there after a
/// restart, and gone when told so.
#[tokio::test]
async fn test_own_ears() {
    const EARS: &str = "/api/v1/processing/ears";
    const PROCESSING: &str = "/api/v1/processing";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let sofa = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../core/tests/fixtures/sofa/netcdf.sofa"
    );
    let sofa = std::fs::read(sofa).unwrap();

    {
        let (_, app) = restored(&path).await;
        let (_, ears) = send(&app, "GET", EARS, None).await;
        assert_eq!(ears["measured"]["directions"], 710);
        assert_eq!(ears["own"], Value::Null);
        let (_, processing) = send(&app, "GET", PROCESSING, None).await;
        assert_eq!(processing["ears"], "measured");

        // They can't be used before they are there.
        let (code, body) = send(&app, "POST", PROCESSING, Some(json!({"ears": "own"}))).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{body}");
        // A file that has none changes nothing.
        let (code, body) = send_file(&app, "x.sofa", b"not ears".to_vec()).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body["error"].as_str().unwrap().contains("HDF5"), "{body}");
        let (code, body) = send_file(&app, "x.sofa", vec![0; (64 << 20) + 1]).await;
        assert_eq!(code, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
        assert!(!dir.path().join("own.ears").exists());

        let (code, ears) = send_file(&app, "x.sofa", sofa.clone()).await;
        assert_eq!(code, StatusCode::OK, "{ears}");
        assert_eq!(ears["own"]["name"], "MIT, KEMAR");
        assert_eq!(ears["own"]["directions"], 28);
        let (_, processing) = send(&app, "GET", PROCESSING, None).await;
        assert_eq!(processing["ears"], "own");
        assert_eq!(processing["binaural"], false, "the rest stays");
    }

    let (_, app) = restored(&path).await;
    let (_, ears) = send(&app, "GET", EARS, None).await;
    assert_eq!(ears["own"]["directions"], 28);
    let (_, processing) = send(&app, "GET", PROCESSING, None).await;
    assert_eq!(processing["ears"], "own");

    // A file that is damaged, or gone: the included ones play, and any other
    // setting can still be changed.
    std::fs::write(dir.path().join("own.ears"), b"ANEARS1").unwrap();
    let (state, app) = restored(&path).await;
    assert_eq!(state.config_view().unwrap().warnings.len(), 2);
    let (_, mut processing) = send(&app, "GET", PROCESSING, None).await;
    assert_eq!(processing["ears"], "measured");
    processing["volume_db"] = json!(-30.0);
    let (code, _) = send(&app, "POST", PROCESSING, Some(processing)).await;
    assert_eq!(code, StatusCode::OK);

    let (code, _) = send_file(&app, "", sofa).await;
    assert_eq!(code, StatusCode::OK);
    let (code, ears) = send(&app, "DELETE", EARS, None).await;
    assert_eq!((code, &ears["own"]), (StatusCode::OK, &Value::Null));
    assert!(!dir.path().join("own.ears").exists());
    let (_, processing) = send(&app, "GET", PROCESSING, None).await;
    assert_eq!(processing["ears"], "measured");
    assert_eq!(processing["volume_db"], -30.0);
}

/// The first title must not come out at full level, and a setup from before
/// that must not change.
#[tokio::test]
async fn test_only_a_new_setup_starts_quietly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let volume = |app: Router| async move {
        let (code, body) = send(&app, "GET", "/api/v1/processing", None).await;
        assert_eq!(code, StatusCode::OK);
        body["volume_db"].as_f64().unwrap()
    };
    let (state, app) = restored(&path).await;
    assert_eq!(volume(app).await, -20.0);
    // It is saved with whatever is changed first.
    state.remember(|c| c.zones.clear()).await;
    let (_, app) = restored(&path).await;
    assert_eq!(volume(app).await, -20.0);

    for (old, want) in [
        ("version = 3\n", 0.0),
        ("version = 1\n\n[processing]\nheadroom_db = 3.0\n", 0.0),
        ("version = 3\n\n[processing]\nvolume_db = -6.0\n", -6.0),
    ] {
        std::fs::write(&path, old).unwrap();
        let (_, app) = restored(&path).await;
        assert_eq!(volume(app).await, want, "{old}");
    }
}

#[tokio::test]
async fn test_unavailable_routes_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    // Routes to a sink that does not exist on this machine.
    let cfg = DaemonConfig {
        layout: audio_ninja::SpeakerLayout::from_preset("stereo"),
        routes: serde_json::from_value(json!([
            {"speaker_id": "FL", "sink_id": "cpal:unplugged interface", "channel": 0},
            {"speaker_id": "FR", "sink_id": "cpal:unplugged interface", "channel": 1}
        ]))
        .unwrap(),
        ..Default::default()
    };
    ConfigStore::new(&path).save(&cfg).unwrap();

    let (_, app) = restored(&path).await;
    let (_, routing) = send(&app, "GET", "/api/v1/routing", None).await;
    assert_eq!(routing["mode"], "auto", "the engine falls back to auto");
    let (_, config) = send(&app, "GET", "/api/v1/config", None).await;
    let warnings = config["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].as_str().unwrap().contains("routing"));

    // An unrelated change must not wipe the stored routes.
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/processing",
        Some(json!({"binaural": true})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let stored = ConfigStore::new(&path).load().unwrap().unwrap();
    assert_eq!(stored.routes, cfg.routes);
    assert!(stored.processing.binaural);
}

#[tokio::test]
async fn test_layout_change_drops_stored_routes_for_removed_speakers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let (_, app) = restored(&path).await;
    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "5.1"})),
    )
    .await;
    send(&app, "POST", "/api/v1/routing", Some(routes_51())).await;
    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;

    let stored = ConfigStore::new(&path).load().unwrap().unwrap();
    let ids: Vec<&str> = stored
        .routes
        .iter()
        .map(|r| r.speaker_id.as_str())
        .collect();
    assert_eq!(ids, ["FL", "FR"]);
    assert_eq!(stored.layout.unwrap().speakers.len(), 2);
}

#[tokio::test]
async fn test_corrupt_file_is_moved_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    std::fs::write(&path, "this is [not toml").unwrap();

    let (_, app) = restored(&path).await;
    let (_, config) = send(&app, "GET", "/api/v1/config", None).await;
    assert_eq!(config["persistent"], true);
    assert!(config["warnings"][0]
        .as_str()
        .unwrap()
        .contains("daemon.toml.invalid"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("daemon.toml.invalid")).unwrap(),
        "this is [not toml"
    );

    // The daemon works and saves afresh.
    send(
        &app,
        "POST",
        "/api/v1/processing",
        Some(json!({"binaural": true})),
    )
    .await;
    assert!(
        ConfigStore::new(&path)
            .load()
            .unwrap()
            .unwrap()
            .processing
            .binaural
    );
}

#[tokio::test]
async fn test_newer_file_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let newer = format!(
        "version = {}\n",
        audio_ninja_daemon::persist::CONFIG_VERSION + 1
    );
    std::fs::write(&path, &newer).unwrap();

    let (_, app) = restored(&path).await;
    send(
        &app,
        "POST",
        "/api/v1/processing",
        Some(json!({"binaural": true})),
    )
    .await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
    let (_, config) = send(&app, "GET", "/api/v1/config", None).await;
    assert_eq!(config["persistent"], false);
}

#[tokio::test]
async fn test_without_config_nothing_is_written() {
    let app = app(AppState::new(OutputKind::Null));
    send(
        &app,
        "POST",
        "/api/v1/processing",
        Some(json!({"binaural": true})),
    )
    .await;
    let (_, config) = send(&app, "GET", "/api/v1/config", None).await;
    assert_eq!(config["persistent"], false);
    assert!(config["path"].is_null());
}
