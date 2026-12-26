// SPDX-License-Identifier: Apache-2.0

//! Bass management through the API, and after a restart.

use axum::{
    body::Body,
    http::Request,
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, bass, layouts, AppState, OutputKind};

fn app(state: AppState) -> Router {
    Router::new()
        .route("/bass", get(bass::get_bass).post(bass::set_bass))
        .route("/layout", post(api::set_layout))
        .route("/layouts", post(layouts::create))
        .route("/routing", post(api::set_routing))
        .route("/config", get(api::get_config))
        .with_state(state)
}

/// Send, check the status, and return the JSON body.
async fn call(app: &Router, want: u16, method: &str, uri: &str, body: Option<Value>) -> Value {
    let mut req = Request::builder().method(method).uri(uri);
    if body.is_some() {
        req = req.header("content-type", "application/json");
    }
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status().as_u16();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, want, "{method} {uri}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn speaker<'a>(view: &'a Value, id: &str) -> &'a Value {
    let all = view["speakers"].as_array().unwrap();
    all.iter().find(|s| s["id"] == id).unwrap()
}

#[tokio::test]
async fn test_settings_change_one_at_a_time() {
    let app = app(AppState::new(OutputKind::Null));
    // Nothing to show without a layout, but the gain can be set.
    assert_eq!(
        call(&app, 200, "GET", "/bass", None).await,
        json!({"lfe_gain_db": 10.0, "speakers": [], "subwoofers": [], "plays_on": [],
               "other_speakers": []})
    );
    call(&app, 200, "POST", "/bass", Some(json!({"lfe_gain_db": 5}))).await;

    call(&app, 200, "POST", "/layout", Some(json!({"preset": "5.1"}))).await;
    let small = json!({"speakers": [{"id": "SL", "size": "small", "crossover_hz": 100},
                                    {"id": "SR", "size": "small"}]});
    let v = call(&app, 200, "POST", "/bass", Some(small)).await;
    assert_eq!(v["lfe_gain_db"], 5.0, "left out, so it stays");
    assert_eq!(v["speakers"].as_array().unwrap().len(), 5);
    assert_eq!(
        speaker(&v, "SL"),
        &json!({"id": "SL", "name": "Side left", "size": "small", "crossover_hz": 100.0,
                "crossed_over": false})
    );
    assert_eq!(speaker(&v, "SR")["crossover_hz"], 80.0);
    assert_eq!(speaker(&v, "FL")["size"], "large");
    assert_eq!(
        v["subwoofers"][0],
        json!({"id": "LFE", "name": "Subwoofer", "level_db": null, "delay_ms": null,
               "levels": null})
    );

    // A subwoofer's level and delay are its route's.
    let routes = json!({"routes": [{"speaker_id": "LFE", "sink_id": "null:8", "channel": 3,
                                    "trim_db": -4.5, "delay_ms": 6.0}]});
    call(&app, 200, "POST", "/routing", Some(routes)).await;
    let v = call(&app, 200, "GET", "/bass", None).await;
    let sub = &v["subwoofers"][0];
    assert_eq!(
        (&sub["level_db"], &sub["delay_ms"]),
        (&json!(-4.5), &json!(6.0))
    );

    let large = json!({"speakers": [{"id": "SL", "size": "large"}]});
    let v = call(&app, 200, "POST", "/bass", Some(large)).await;
    assert_eq!(speaker(&v, "SL")["size"], "large");
    assert_eq!(speaker(&v, "SL")["crossover_hz"], 100.0, "kept for later");
}

#[tokio::test]
async fn test_what_makes_no_sense_is_refused() {
    let app = app(AppState::new(OutputKind::Null));
    call(&app, 200, "POST", "/layout", Some(json!({"preset": "5.1"}))).await;
    for (bad, why) in [
        (json!({"lfe_gain_db": 16}), "lfe_gain_db"),
        (
            json!({"speakers": [{"id": "SL", "crossover_hz": 20}]}),
            "crossover_hz of SL",
        ),
        (
            json!({"speakers": [{"id": "XX"}]}),
            "XX is not in the layout",
        ),
        (
            json!({"speakers": [{"id": "LFE", "size": "small"}]}),
            "is a subwoofer",
        ),
    ] {
        let v = call(&app, 400, "POST", "/bass", Some(bad)).await;
        assert!(v["error"].as_str().unwrap().contains(why), "{v}");
    }
    let odd = json!({"speakers": [{"id": "SL", "size": "tiny"}]});
    call(&app, 422, "POST", "/bass", Some(odd)).await;
    let v = call(&app, 200, "GET", "/bass", None).await;
    assert_eq!(v["lfe_gain_db"], 10.0);
    assert_eq!(speaker(&v, "SL")["size"], "large");
}

/// Settings go by speaker id, so a layout that is not in use can be set too.
#[tokio::test]
async fn test_speakers_of_other_layouts_and_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let restored = || async {
        let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
        state.restore().await;
        app(state)
    };
    let first = restored().await;
    let desk = json!({"name": "Desk", "speakers": [{"id": "desk-left", "label": "M+030"},
                                                   {"id": "FL", "label": "M+060"}]});
    call(&first, 201, "POST", "/layouts", Some(desk)).await;
    call(
        &first,
        200,
        "POST",
        "/layout",
        Some(json!({"preset": "5.1"})),
    )
    .await;
    let small = json!({"speakers": [{"id": "desk-left", "size": "small", "crossover_hz": 120},
                                    {"id": "FL", "size": "small"}], "lfe_gain_db": 0});
    let v = call(&first, 200, "POST", "/bass", Some(small)).await;
    let others = json!([{"speaker_id": "desk-left", "size": "small", "crossover_hz": 120.0}]);
    assert_eq!(v["other_speakers"], others);
    drop(first);

    let again = restored().await;
    assert_eq!(call(&again, 200, "GET", "/bass", None).await, v);
    drop(again);

    // A broken section is reported, kept, and the defaults play.
    let text = std::fs::read_to_string(&path).unwrap();
    let broken = text.replace("lfe_gain_db = 0.0", "lfe_gain_db = 60.0");
    assert_ne!(broken, text);
    std::fs::write(&path, broken).unwrap();
    let app = restored().await;
    let v = call(&app, 200, "GET", "/bass", None).await;
    assert_eq!(v["lfe_gain_db"], 10.0);
    let cfg = call(&app, 200, "GET", "/config", None).await;
    let warnings = cfg["warnings"].to_string();
    assert!(warnings.contains("bass management ignored"), "{warnings}");
}
