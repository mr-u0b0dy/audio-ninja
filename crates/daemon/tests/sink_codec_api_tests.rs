// SPDX-License-Identifier: Apache-2.0

//! Choosing a sink's codec through the API, and keeping it over a restart.
//! In its own test binary because the servers are installed process-wide.

use std::sync::Arc;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::sink::{probe_sink, rtp, set_codec, snapcast, SinkCodec};
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, AppState, OutputKind};

fn app(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/sinks/codec", post(api::set_sink_codec))
        .route("/api/v1/config", get(api::get_config))
        .with_state(state)
}

async fn choose(app: &Router, sink_id: &str, codec: &str) -> (StatusCode, Value) {
    let body = json!({ "sink_id": sink_id, "codec": codec }).to_string();
    let req = Request::post("/api/v1/sinks/codec")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn selected(id: &str) -> SinkCodec {
    probe_sink(id).unwrap().codec.unwrap().selected
}

#[tokio::test]
async fn test_codec_is_chosen_checked_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("daemon.toml"));
    let state = AppState::with_config(OutputKind::Null, store.clone());
    let app_ = app(state);

    // Neither server is on yet.
    let (code, body) = choose(&app_, "rtp:left", "opus").await;
    assert_eq!(code, StatusCode::NOT_FOUND, "{body}");
    assert!(body.to_string().contains("--speaker-port"), "{body}");

    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let speakers = rtp::RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock.clone(), 1).unwrap();
    assert!(rtp::install(speakers).is_ok());
    assert!(snapcast::install(snapcast::SnapcastServer::new(clock)).is_ok());

    // Speakers need not be there.
    let (code, body) = choose(&app_, "rtp:left", "opus").await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["codec"]["selected"], "opus");
    let (code, body) = choose(&app_, "snapcast:00:11:22:33:44:55", "FLAC").await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["codec"]["available"], json!(["pcm", "flac", "opus"]));

    for (id, codec, want, says) in [
        ("rtp:left", "flac", StatusCode::BAD_REQUEST, "pcm or opus"),
        (
            "rtp:left",
            "mp3",
            StatusCode::BAD_REQUEST,
            "pcm, flac or opus",
        ),
        ("rtp:a b", "opus", StatusCode::NOT_FOUND, "rtp:a b"),
        ("null:2", "opus", StatusCode::BAD_REQUEST, "Snapcast"),
        ("nothing", "opus", StatusCode::NOT_FOUND, "nothing"),
    ] {
        let (code, body) = choose(&app_, id, codec).await;
        assert_eq!(code, want, "{id} {codec}: {body}");
        assert!(body.to_string().contains(says), "{id} {codec}: {body}");
    }

    // A restart: the codecs come back; one this version does not know is
    // reported and costs nothing else.
    let mut cfg = store.load().unwrap().unwrap();
    assert_eq!(cfg.codecs.len(), 2);
    cfg.codecs[1].codec = "lc3".into();
    store.save(&cfg).unwrap();
    set_codec("rtp:left", SinkCodec::Pcm).unwrap();
    set_codec("snapcast:00:11:22:33:44:55", SinkCodec::Pcm).unwrap();
    let state = AppState::with_config(OutputKind::Null, store.clone());
    state.restore().await;
    assert_eq!(selected("rtp:left"), SinkCodec::Opus);
    assert_eq!(selected("snapcast:00:11:22:33:44:55"), SinkCodec::Pcm);
    let view = state.config_view().unwrap();
    assert!(view.warnings.iter().any(|w| w.contains("lc3")), "{view:?}");
    assert_eq!(view.config.codecs.len(), 2, "kept in the file");

    // Back to PCM: nothing left to store for it.
    let (code, _) = choose(&app(state), "rtp:left", "pcm").await;
    assert_eq!(code, StatusCode::OK);
    let cfg = store.load().unwrap().unwrap();
    assert!(cfg.codecs.iter().all(|c| c.sink_id != "rtp:left"));
}
