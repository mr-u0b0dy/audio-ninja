// SPDX-License-Identifier: Apache-2.0

//! Layout model v2 (roadmap L1): named speakers with stable ids, through the
//! API, the setup file and a restart; routes keyed by speaker id; setups
//! saved before v2.

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::get,
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::{ConfigStore, CONFIG_VERSION};
use audio_ninja_daemon::{api, AppState, OutputKind};

fn app(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/layout", get(api::get_layout).post(api::set_layout))
        .route(
            "/api/v1/routing",
            get(api::get_routing).post(api::set_routing),
        )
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

async fn restored(path: &std::path::Path) -> Router {
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(path));
    state.restore().await;
    app(state)
}

async fn ok(app: &Router, method: &str, uri: &str, body: Option<Value>) -> Value {
    let (code, body) = send(app, method, uri, body).await;
    assert_eq!(code, StatusCode::OK, "{method} {uri}: {body}");
    body
}

/// A 13-speaker room that matches no preset: custom ids, a mix of labelled
/// and unlabelled speakers, two subwoofers.
fn room_13() -> Value {
    json!({
        "name": "Living room",
        "based_on": "7.1.4",
        "speakers": [
            {"id": "left", "name": "Bookshelf left", "label": "M+030", "azimuth": -28.0, "elevation": 0.0, "distance": 2.6},
            {"id": "right", "name": "Bookshelf right", "label": "M-030", "azimuth": 31.0, "elevation": 0.0, "distance": 2.5},
            {"id": "centre", "name": "Centre", "label": "M+000", "azimuth": 0.0, "elevation": -5.0, "distance": 2.4},
            {"id": "sub-front", "name": "Front sub", "label": "LFE1", "kind": "subwoofer", "azimuth": -40.0, "elevation": -20.0, "distance": 2.8},
            {"id": "sub-back", "name": "Back sub", "label": "LFE2", "azimuth": 150.0, "elevation": -20.0, "distance": 3.1},
            {"id": "wide-l", "name": "Wide left", "label": "M+060", "azimuth": -60.0, "elevation": 0.0, "distance": 2.2},
            {"id": "wide-r", "name": "Wide right", "label": "M-060", "azimuth": 60.0, "elevation": 0.0, "distance": 2.2},
            {"id": "sofa-l", "name": "Sofa left", "label": "M+110", "azimuth": -105.0, "elevation": 5.0, "distance": 1.3},
            {"id": "sofa-r", "name": "Sofa right", "label": "M-110", "azimuth": 112.0, "elevation": 5.0, "distance": 1.4},
            {"id": "ceiling-fl", "name": "Ceiling front left", "label": "U+045", "azimuth": -45.0, "elevation": 50.0, "distance": 2.0},
            {"id": "ceiling-fr", "name": "Ceiling front right", "label": "U-045", "azimuth": 45.0, "elevation": 50.0, "distance": 2.0},
            {"id": "ceiling-back", "name": "Ceiling back", "azimuth": 180.0, "elevation": 60.0, "distance": 1.8},
            {"id": "kitchen", "name": "Kitchen", "azimuth": 135.0, "elevation": 0.0, "distance": 5.5}
        ]
    })
}

/// The fields a client sent, as the daemon gives them back.
fn speakers_as_sent(layout: &Value) -> Vec<(String, String, Value, String, f64, f64, f64)> {
    layout["speakers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["id"].as_str().unwrap().to_string(),
                s["name"].as_str().unwrap().to_string(),
                s["label"].clone(),
                s["kind"].as_str().unwrap_or("full_range").to_string(),
                s["azimuth"].as_f64().unwrap(),
                s["elevation"].as_f64().unwrap(),
                s["distance"].as_f64().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn test_custom_13_speaker_layout_round_trips_through_api_and_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let mut sent = room_13();
    // LFE labels make a subwoofer even when `kind` is left out.
    sent["speakers"][4]["kind"] = json!("subwoofer");

    let app = restored(&path).await;
    let answer = ok(&app, "POST", "/api/v1/layout", Some(room_13())).await;
    let got = ok(&app, "GET", "/api/v1/layout", None).await;
    assert_eq!(answer, got);
    assert_eq!(got["name"], "Living room");
    assert_eq!(got["based_on"], "7.1.4");
    assert_eq!(speakers_as_sent(&got), speakers_as_sent(&sent));
    assert_eq!(got["speakers"].as_array().unwrap().len(), 13);
    // Fields kept for clients written before v2.
    assert_eq!(got["speakers"][3]["role"], "Subwoofer");
    assert_eq!(got["speakers"][0]["role"], "FrontLeft");
    assert_eq!(got["speakers"][12]["role"], json!({"Custom": "kitchen"}));
    assert!(got["speakers"][0]["position"]["x"].as_f64().unwrap() < 0.0);

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains(&format!("version = {CONFIG_VERSION}")),
        "{text}"
    );
    assert!(!text.contains("role"), "v2 files have no roles: {text}");

    // A new daemon reads the same layout back.
    let app = restored(&path).await;
    assert_eq!(ok(&app, "GET", "/api/v1/layout", None).await, got);
}

#[tokio::test]
async fn test_routes_keyed_by_speaker_id_survive_a_position_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let app = restored(&path).await;
    ok(&app, "POST", "/api/v1/layout", Some(room_13())).await;
    let routes = json!({"routes": [
        {"speaker_id": "left", "sink_id": "null:16", "channel": 0, "trim_db": -1.5},
        {"speaker_id": "sofa-r", "sink_id": "null:16", "channel": 8, "delay_ms": 3.0},
        {"speaker_id": "kitchen", "sink_id": "null:16", "channel": 12}
    ]});
    let before = ok(&app, "POST", "/api/v1/routing", Some(routes)).await["routes"].clone();
    assert_eq!(before.as_array().unwrap().len(), 3);

    // Move the kitchen speaker, rename the left one, relabel the sofa one.
    let mut edited = room_13();
    edited["speakers"][12]["azimuth"] = json!(150.0);
    edited["speakers"][12]["distance"] = json!(6.0);
    edited["speakers"][0]["name"] = json!("Floorstander left");
    edited["speakers"][8]["label"] = json!("M-135");
    edited["speakers"][8]["azimuth"] = json!(135.0);
    ok(&app, "POST", "/api/v1/layout", Some(edited)).await;

    let routing = ok(&app, "GET", "/api/v1/routing", None).await;
    assert_eq!(routing["mode"], "manual");
    assert_eq!(routing["routes"], before);
    let layout = ok(&app, "GET", "/api/v1/layout", None).await;
    assert_eq!(layout["speakers"][12]["azimuth"], 150.0);
    assert_eq!(layout["speakers"][0]["name"], "Floorstander left");

    // The file kept them too, and a restart brings them back.
    let stored = ConfigStore::new(&path).load().unwrap().unwrap();
    assert_eq!(stored.routes.len(), 3);
    let app = restored(&path).await;
    assert_eq!(
        ok(&app, "GET", "/api/v1/routing", None).await["routes"],
        before
    );
}

#[tokio::test]
async fn test_a_v0_1_setup_loads_with_its_routes() {
    // Written by the v0.1 daemon (config version 1): a 13-speaker layout in
    // the old shape (roles and Cartesian positions) and two routes.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    std::fs::write(&path, include_str!("fixtures/config-v1-13-speakers.toml")).unwrap();

    let stored = ConfigStore::new(&path).load().unwrap().unwrap();
    assert_eq!(stored.version, CONFIG_VERSION);
    let layout = stored.layout.clone().unwrap();
    assert_eq!(layout.based_on.as_deref(), Some("9.1.6"));
    assert_eq!(
        layout.ids(),
        ["FL", "FR", "C", "LFE", "SL", "SR", "RL", "RR", "TFL", "TFR", "TRL", "TRR", "WL"]
    );
    let wl = layout.by_id("WL").unwrap();
    assert_eq!(wl.label.as_deref(), Some("M+060"));
    assert_eq!(wl.name, "Wide left");
    assert!((wl.azimuth + 60.0).abs() < 0.01, "{}", wl.azimuth);
    assert!(layout.by_id("LFE").unwrap().is_subwoofer());
    let labels: std::collections::HashSet<_> = layout
        .speakers
        .iter()
        .filter_map(|s| s.label.clone())
        .collect();
    assert_eq!(labels.len(), 13, "every role became a distinct label");

    let app = restored(&path).await;
    let got = ok(&app, "GET", "/api/v1/layout", None).await;
    assert_eq!(got["speakers"].as_array().unwrap().len(), 13);
    assert_eq!(got["speakers"][0]["role"], "FrontLeft");
    let routing = ok(&app, "GET", "/api/v1/routing", None).await;
    assert_eq!(routing["mode"], "manual");
    let ids: Vec<&str> = routing["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["speaker_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["FL", "WL"]);
    assert_eq!(routing["routes"][0]["trim_db"], -2.0);

    // The next save writes version 3, which reads back the same.
    let store = ConfigStore::new(&path);
    store.save(&stored).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("label = \"M+060\""), "{text}");
    assert_eq!(store.load().unwrap().unwrap(), stored);
}

#[tokio::test]
async fn test_v0_1_requests_are_still_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let app = restored(&dir.path().join("daemon.toml")).await;

    let preset = ok(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "5.1"})),
    )
    .await;
    assert_eq!(preset["name"], "5.1");
    assert_eq!(preset["based_on"], "5.1");
    assert_eq!(preset["speakers"][3]["id"], "LFE");
    assert_eq!(preset["speakers"][3]["kind"], "subwoofer");

    let uuid = "550e8400-e29b-41d4-a716-446655440000";
    let old = ok(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"speakers": [
            {"speaker_id": uuid, "azimuth": -30.0, "elevation": 0.0, "distance": 2.0},
            {"speaker_id": "6ba7b810-9dad-11d1-80b4-00c04fd430c8", "azimuth": 30.0, "elevation": 0.0, "distance": 2.0}
        ]})),
    )
    .await;
    assert_eq!(old["name"], "custom");
    assert_eq!(old["speakers"][0]["id"], uuid);
    assert_eq!(old["speakers"][0]["name"], uuid);
    assert_eq!(old["speakers"][0]["kind"], "full_range");
    assert_eq!(old["speakers"][0]["azimuth"], -30.0);

    // A label alone places the speaker at its nominal position.
    let by_label = ok(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"speakers": [{"id": "top", "label": "T+000"}, {"id": "l", "label": "m+030"}]})),
    )
    .await;
    assert_eq!(by_label["speakers"][0]["elevation"], 90.0);
    assert_eq!(by_label["speakers"][1]["label"], "M+030");
    assert_eq!(by_label["speakers"][1]["azimuth"], -30.0);
}

#[tokio::test]
async fn test_bad_layouts_are_refused_and_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let app = restored(&dir.path().join("daemon.toml")).await;
    ok(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;

    let many: Vec<Value> = (0..65)
        .map(|i| json!({"id": format!("s{i}"), "azimuth": (i as f64) * 5.0 - 160.0}))
        .collect();
    let cases = [
        (json!({"speakers": many}), "at most 64"),
        (
            json!({"speakers": [{"id": "a", "azimuth": 0}, {"id": "a", "azimuth": 10}]}),
            "used twice",
        ),
        (
            json!({"speakers": [{"id": "a", "label": "M+30"}]}),
            "BS.2051",
        ),
        (
            json!({"speakers": [{"id": "a b", "azimuth": 0}]}),
            "not valid",
        ),
        (json!({"speakers": [{"id": "a"}]}), "azimuth or a label"),
        (
            json!({"speakers": [{"id": "a", "label": "LFE1", "kind": "full_range"}]}),
            "subwoofer",
        ),
        (
            json!({"speakers": [{"id": "a", "azimuth": 0, "distance": 0}]}),
            "distance",
        ),
        (json!({"preset": "11.1"}), "unknown preset"),
        (json!({}), "preset or speakers"),
    ];
    for (body, why) in cases {
        let (code, answer) = send(&app, "POST", "/api/v1/layout", Some(body.clone())).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{body}");
        let msg = answer["error"].as_str().unwrap_or_default();
        assert!(msg.contains(why), "{body}: {msg}");
    }
    let layout = ok(&app, "GET", "/api/v1/layout", None).await;
    assert_eq!(layout["name"], "stereo");
}
