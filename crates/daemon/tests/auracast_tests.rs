// SPDX-License-Identifier: Apache-2.0

//! The settings of the Auracast broadcast through the API. Nothing here turns it
//! on: that would change the sound system of the computer the tests run on.

use axum::{
    body::Body,
    http::Request,
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{auracast, AppState, OutputKind};

async fn call(app: &Router, want: u16, body: Option<Value>) -> Value {
    let method = if body.is_some() { "POST" } else { "GET" };
    let req = Request::builder().method(method).uri("/auracast");
    let req = req.header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status().as_u16();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, want, "{text}");
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn test_settings_are_kept_and_the_code_is_shown_nowhere() {
    let dir = tempfile::tempdir().unwrap();
    let setup = dir.path().join("daemon.toml");
    let start = || async {
        let state = AppState::with_config(OutputKind::Null, ConfigStore::new(setup.clone()));
        state.restore().await;
        Router::new()
            .route("/auracast", get(auracast::get_auracast))
            .route("/auracast", post(auracast::set_auracast))
            .with_state(state)
    };
    let app = start().await;
    let v = call(&app, 200, None).await;
    assert_eq!(v["state"], "off");
    assert_eq!(v["name"], "Audio Ninja");
    assert_eq!(v["quality"], "high");
    assert_eq!(v["code_set"], false);
    assert_eq!(v["sink_id"], "bluetooth:auracast");
    assert_eq!(
        v["available"],
        cfg!(all(target_os = "linux", feature = "auracast"))
    );
    assert_eq!(v["available"], v["unavailable"].is_null());

    for bad in [
        json!({ "name": "abc" }),
        json!({ "code": "Café!" }),
        json!({ "code": "x".repeat(17), "name": "Garden" }),
    ] {
        let e = call(&app, 400, Some(bad)).await;
        assert!(e["error"].as_str().unwrap().contains("4 to"), "{e}");
    }
    let change = json!({ "name": "Garden", "code": "Quiet please", "quality": "standard" });
    let v = call(&app, 200, Some(change)).await;
    assert!(!v.to_string().contains("Quiet"));

    let app = start().await;
    let v = call(&app, 200, None).await;
    assert_eq!(v["name"], "Garden");
    assert_eq!(v["quality"], "standard");
    assert_eq!(v["code_set"], true);
    assert!(!std::fs::read_to_string(&setup).unwrap().contains("Quiet"));
    let file = dir.path().join(auracast::CODE_FILE);
    assert!(std::fs::read_to_string(&file).unwrap().contains("Quiet"));

    let v = call(&app, 200, Some(json!({ "code": "" }))).await;
    assert_eq!(v["code_set"], false);
    assert!(!file.exists());
}

#[cfg(not(all(target_os = "linux", feature = "auracast")))]
#[tokio::test]
async fn test_says_why_it_cannot() {
    let app = Router::new()
        .route("/auracast", post(auracast::set_auracast))
        .with_state(AppState::new(OutputKind::Null));
    let e = call(&app, 409, Some(json!({ "enabled": true }))).await;
    assert!(!e["error"].as_str().unwrap().is_empty());
}
