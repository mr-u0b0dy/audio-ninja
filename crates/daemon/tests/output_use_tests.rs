// SPDX-License-Identifier: Apache-2.0

//! Bluetooth outputs and marked stereo zones through the API, and after a
//! restart. Null outputs marked as Bluetooth stand in for real speakers. Every
//! test has output ids of its own, because the choices are process-wide.

use axum::{
    body::Body,
    http::Request,
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, outputs, streams, AppState, OutputKind};

fn app(state: AppState) -> Router {
    Router::new()
        .route("/sinks", get(api::list_sinks))
        .route("/sinks/use", post(outputs::set_use))
        .route("/sinks/default", post(api::set_default_sink))
        .route("/layout", post(api::set_layout))
        .route("/routing", get(api::get_routing).post(api::set_routing))
        .route("/routing/test-tone", post(api::test_tone))
        .route("/zones", get(streams::get_zones).post(streams::set_zones))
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

async fn post_ok(app: &Router, uri: &str, body: Value) -> Value {
    call(app, 200, "POST", uri, Some(body)).await
}

async fn refused(app: &Router, status: u16, uri: &str, body: Value) -> String {
    let v = call(app, status, "POST", uri, Some(body)).await;
    v["error"].as_str().unwrap().to_string()
}

fn wire(speaker: &str, sink: &str, channel: usize) -> Value {
    json!({ "speaker_id": speaker, "sink_id": sink, "channel": channel })
}

#[tokio::test]
async fn test_a_bluetooth_output_from_zone_to_one_speaker_and_back() {
    let app = app(AppState::new(OutputKind::Null));
    post_ok(&app, "/layout", json!({"preset": "stereo"})).await;

    // Bluetooth means stereo zone, until the user says otherwise.
    let bt = "null:21";
    let v = post_ok(
        &app,
        "/sinks/use",
        json!({"sink_id": bt, "bluetooth": true}),
    )
    .await;
    assert_eq!(v["sink"]["capabilities"]["stereo_zone"], true);
    assert_eq!(
        v["sink"]["local"],
        json!({
            "bluetooth": true, "use_as": "stereo_zone", "expected_latency_ms": 200,
            "speaker_channels": 2, "channel_order": "wave", "le_audio": false,
        })
    );
    assert_eq!(v.get("warning"), None);
    let both = json!({"routes": [wire("FL", "null:4", 0), wire("FR", bt, 0)]});
    let e = refused(&app, 400, "/routing", both.clone()).await;
    assert!(e.contains("use it as one speaker"), "{e}");
    post_ok(&app, "/zones", json!({"zones": [bt]})).await;

    // As one speaker it leaves the zones, and the answer says what it costs.
    let one = json!({"sink_id": bt, "use_as": "one_speaker"});
    let v = post_ok(&app, "/sinks/use", one).await;
    let warning = v["warning"].as_str().unwrap();
    assert!(warning.contains("about 200 ms later"), "{warning}");
    assert!(warning.contains("wander"), "{warning}");
    let zones = call(&app, 200, "GET", "/zones", None).await;
    assert_eq!(zones["zones"], json!([]));
    post_ok(&app, "/routing", both).await;

    // While it plays (a test tone), the wired output waits for it.
    post_ok(&app, "/routing/test-tone", json!({"speaker_id": "FR"})).await;
    let v = call(&app, 200, "GET", "/sinks", None).await;
    assert_eq!(v["added_delay_ms"], 200.0);
    let open = |id: &str| {
        let all = v["active"].as_array().unwrap();
        all.iter().find(|s| s["id"] == id).unwrap().clone()
    };
    assert_eq!(open(bt)["device_latency_ms"], 200.0);
    assert_eq!(open("null:4")["master"], true);

    // Its latency can be tuned while it is open.
    let v = post_ok(
        &app,
        "/sinks/use",
        json!({"sink_id": bt, "latency_ms": 260}),
    )
    .await;
    assert_eq!(
        v["sink"]["local"]["use_as"], "one_speaker",
        "left as it was"
    );
    let v = call(&app, 200, "GET", "/sinks", None).await;
    assert_eq!(v["added_delay_ms"], 260.0);

    // Not a zone again while a speaker is wired to it.
    let back = json!({"sink_id": bt, "use_as": null});
    let e = refused(&app, 409, "/sinks/use", back.clone()).await;
    assert!(e.contains("FR is wired to null:21"), "{e}");
    post_ok(&app, "/routing/test-tone", json!({"speaker_id": null})).await;
    post_ok(
        &app,
        "/routing",
        json!({"routes": [wire("FL", "null:4", 0)]}),
    )
    .await;
    let v = post_ok(&app, "/sinks/use", back).await;
    assert_eq!(v["sink"]["local"]["use_as"], "stereo_zone");
}

#[tokio::test]
async fn test_what_an_output_cannot_be() {
    let app = app(AppState::new(OutputKind::Null));
    let zone = |id: &str| json!({"sink_id": id, "use_as": "stereo_zone"});
    let e = refused(&app, 400, "/sinks/use", zone("null:22")).await;
    assert!(e.contains("22 channels"), "{e}");
    // Any output with two channels can be a zone, or with one.
    let v = post_ok(&app, "/sinks/use", zone("null:1")).await;
    assert_eq!(v["sink"]["channels"], 2);
    assert_eq!(v["sink"]["local"]["bluetooth"], false);
    post_ok(&app, "/zones", json!({"zones": ["null:1"]})).await;

    let one = json!({"sink_id": "null:22", "use_as": "one_speaker"});
    let e = refused(&app, 400, "/sinks/use", one).await;
    assert!(e.contains("only a Bluetooth output"), "{e}");
    let e = refused(
        &app,
        400,
        "/sinks/use",
        json!({"sink_id": "null:22", "latency_ms": 351}),
    )
    .await;
    assert!(e.contains("at most 350"), "{e}");
    let e = refused(
        &app,
        400,
        "/sinks/use",
        json!({"sink_id": "null:22", "use_as": "mono"}),
    )
    .await;
    assert!(e.contains("one_speaker"), "{e}");
    refused(&app, 400, "/sinks/use", zone("snapcast:den")).await;
    refused(&app, 404, "/sinks/use", zone("cpal:nowhere")).await;
}

#[tokio::test]
async fn test_the_choice_and_older_wiring_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = || ConfigStore::new(dir.path().join("daemon.toml"));
    // As the daemon saved it before Bluetooth outputs were told apart, but
    // for `[[outputs]]`, which is what macOS and Windows would have found out.
    std::fs::write(
        store().path(),
        "version = 3\n\n\
         [[routes]]\nspeaker_id = \"FL\"\nsink_id = \"null:4\"\nchannel = 0\n\n\
         [[routes]]\nspeaker_id = \"FR\"\nsink_id = \"null:23\"\nchannel = 0\n\n\
         [[outputs]]\nsink_id = \"null:23\"\nbluetooth = true\n\n\
         [[outputs]]\nsink_id = \"null:24\"\nuse_as = \"something new\"\n",
    )
    .unwrap();
    let state = AppState::with_config(OutputKind::Null, store());
    let first = app(state.clone());
    post_ok(&first, "/layout", json!({"preset": "stereo"})).await;
    state.restore().await;
    let v = call(&first, 200, "GET", "/config", None).await;
    let warnings = v["warnings"].to_string();
    assert!(warnings.contains("FR is wired to null:23"), "{warnings}");
    assert!(warnings.contains("something new"), "{warnings}");
    // The rest of the room plays on.
    let v = call(&first, 200, "GET", "/routing", None).await;
    assert_eq!(v["routes"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["routes"][0]["speaker_id"], "FL");

    let one = json!({"sink_id": "null:23", "use_as": "one_speaker", "latency_ms": 150});
    post_ok(&first, "/sinks/use", one).await;
    let both = json!({"routes": [wire("FL", "null:4", 0), wire("FR", "null:23", 0)]});
    post_ok(&first, "/routing", both).await;

    let state = AppState::with_config(OutputKind::Null, store());
    state.restore().await;
    let second = app(state);
    let v = call(&second, 200, "GET", "/routing", None).await;
    assert_eq!(v["routes"].as_array().unwrap().len(), 2, "{v}");
    let v = call(&second, 200, "GET", "/config", None).await;
    let saved = v["config"]["outputs"].as_array().unwrap();
    assert!(
        saved.contains(&json!({"sink_id": "null:23", "bluetooth": true,
        "use_as": "one_speaker", "latency_ms": 150})),
        "{saved:?}"
    );
}
