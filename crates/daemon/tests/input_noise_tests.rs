// SPDX-License-Identifier: Apache-2.0

//! Taking noise out of an input over HTTP: at once if it plays, and saved for
//! the next time.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::denoise::NoiseReduction;
use audio_ninja::live;
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, inputs, AppState, OutputKind};

const RATE: u32 = 48_000;

fn app(state: &AppState) -> Router {
    Router::new()
        .route(
            "/api/v1/input/noise-reduction",
            post(inputs::set_noise_reduction),
        )
        .route("/api/v1/input/devices", get(api::list_input_devices))
        .with_state(state.clone())
}

async fn choose(state: &AppState, body: Value) -> (StatusCode, Value) {
    let request = Request::post("/api/v1/input/noise-reduction")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app(state).oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX);
    let bytes = bytes.await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn play(state: &AppState, input: live::LiveInput) {
    let audio = state.engine.read().await.audio();
    tokio::task::spawn_blocking(move || audio.load_live(input).unwrap())
        .await
        .unwrap();
}

async fn level_now(state: &AppState) -> Option<NoiseReduction> {
    let live = state.engine.read().await.audio().snapshot().live;
    live.unwrap().stats.noise_reduction.map(|n| n.level)
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_the_input_that_plays_and_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    let (status, body) = choose(&state, json!({ "level": "light" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "nothing plays: {body}");

    let (_writer, input) = live::channel("Line In", RATE, 2, 30);
    play(&state, input).await;
    assert_eq!(level_now(&state).await, None);
    let (status, body) = choose(&state, json!({ "level": "strong" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({ "device": "Line In", "level": "strong", "playing": true })
    );
    assert_eq!(level_now(&state).await, Some(NoiseReduction::Strong));

    // Another daemon reads it, and uses it when that input is opened.
    let next = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    let saved = inputs::noise_reduction(&next, "Line In");
    assert_eq!(saved, NoiseReduction::Strong);
    assert_eq!(inputs::noise_reduction(&next, "Mic"), NoiseReduction::Off);
    let (_writer, mut input) = live::channel("Line In", 44_100, 1, 30);
    inputs::prepare(&mut input, saved);
    assert_eq!(
        input.stats().noise_reduction.unwrap().level,
        NoiseReduction::Strong
    );

    // Unplugged, it can still be turned off, which leaves nothing in the file.
    let (status, body) = choose(&next, json!({ "device": "Line In", "level": "off" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["playing"], false);
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(!file.contains("noise_reduction"), "{file}");
}

#[tokio::test(flavor = "multi_thread")]
async fn is_refused_for_what_has_no_noise() {
    let state = AppState::new(OutputKind::Null);
    let (status, body) = choose(&state, json!({ "device": "system", "level": "light" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = choose(&state, json!({ "device": "no such", "level": "light" })).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // What the computer plays comes in through an input as well.
    let (_writer, mut input) = live::channel("BlackHole", RATE, 2, 30);
    input.set_captures("BlackHole");
    inputs::prepare(&mut input, NoiseReduction::Light);
    assert!(input.stats().noise_reduction.is_none());

    let request = Request::get("/api/v1/input/devices");
    let response = app(&state)
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX);
    let devices: Vec<Value> = serde_json::from_slice(&bytes.await.unwrap()).unwrap();
    for d in devices {
        let none = ["loopback", "monitor"].contains(&d["device_type"].as_str().unwrap());
        assert_eq!(d["noise_reduction"].is_null(), none, "{d}");
    }
}
