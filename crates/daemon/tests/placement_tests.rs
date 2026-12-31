// SPDX-License-Identifier: Apache-2.0

//! Finding where speakers stand, over HTTP, with null outputs and the
//! daemon's own simulated microphone, which goes where it is asked to.

use std::time::{Duration, Instant};

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post, put},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::{api, layouts, placement, simulated_mic, AppState, OutputKind};

struct Daemon(Router);

impl Daemon {
    async fn start() -> Self {
        let state = AppState::new(OutputKind::Null);
        let audio = state.engine.read().await.audio();
        let state = state.with_recorder(simulated_mic::recorder(audio));
        Self(
            Router::new()
                .route("/layout", get(api::get_layout).post(api::set_layout))
                .route("/layouts", post(layouts::create))
                .route(
                    "/layouts/{id}",
                    put(layouts::update).get(layouts::get_saved),
                )
                .route("/routing", get(api::get_routing).post(api::set_routing))
                .route("/calibration/start", post(api::calibration_start))
                .route("/calibration/status", get(api::calibration_status))
                .route("/placement", get(placement::view))
                .route("/placement/measure", post(placement::measure))
                .route("/placement/cancel", post(placement::cancel))
                .route("/placement/known", post(placement::set_known))
                .route("/placement/apply", post(placement::apply))
                .route("/placement/undo", post(placement::undo))
                .with_state(state),
        )
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let request = Request::builder().method(method).uri(uri);
        let request = match body {
            Some(v) => request
                .header("content-type", "application/json")
                .body(Body::from(v.to_string())),
            None => request.body(Body::empty()),
        };
        let answer = self.0.clone().oneshot(request.unwrap()).await.unwrap();
        let status = answer.status();
        let bytes = axum::body::to_bytes(answer.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(&self, uri: &str) -> Value {
        let (code, body) = self.send("GET", uri, None).await;
        assert_eq!(code, StatusCode::OK, "{uri}: {body}");
        body
    }

    async fn post(&self, uri: &str, body: Value) -> Value {
        let (code, answer) = self.send("POST", uri, Some(body)).await;
        assert!(code.is_success(), "{uri}: {code} {answer}");
        answer
    }

    /// The error of a call that has to be refused with 409.
    async fn conflict(&self, uri: &str, body: Value) -> String {
        let (code, answer) = self.send("POST", uri, Some(body)).await;
        assert_eq!(code, StatusCode::CONFLICT, "{uri}: {answer}");
        answer["error"].as_str().unwrap().to_string()
    }

    async fn wait(&self, uri: &str, run: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            let status = self.get(uri).await;
            let running = status.pointer(run).unwrap();
            if !running["running"].as_bool().unwrap() {
                assert_eq!(running["state"], "done", "{running}");
                return status;
            }
            assert!(Instant::now() < deadline, "never done: {running}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn calibrate(&self, speakers: &[&str]) {
        let body = json!({ "speakers": speakers, "sweep_seconds": 1.0, "repeats": 1 });
        self.post("/calibration/start", body).await;
        self.wait("/calibration/status", "").await;
    }

    async fn listen_from(&self, place: &str) -> Value {
        self.post("/placement/measure", json!({ "place": place }))
            .await;
        self.wait("/placement", "/run").await
    }

    async fn wire(&self, routes: &[(&str, &str, usize)]) {
        let routes: Vec<Value> = routes
            .iter()
            .map(|(id, sink, ch)| json!({ "speaker_id": id, "sink_id": sink, "channel": ch }))
            .collect();
        self.post("/routing", json!({ "routes": routes })).await;
    }
}

fn speaker<'a>(of: &'a Value, id: &str) -> &'a Value {
    let speakers = of["speakers"].as_array().unwrap();
    let is = |s: &&Value| s["speaker_id"] == id || s["id"] == id;
    speakers.iter().find(is).unwrap()
}

fn near(value: &Value, want: f64, within: f64) {
    let got = value.as_f64().unwrap_or_else(|| panic!("{value}"));
    assert!((got - want).abs() <= within, "{got}, not {want}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_finds_speakers_and_moves_them_only_when_told() {
    let daemon = Daemon::start().await;
    let sink = "null:8";
    let saved = json!({ "name": "Den", "preset": "5.1" });
    daemon.post("/layout", saved).await;
    daemon.post("/layouts", json!({})).await;
    daemon
        .wire(&[
            ("FL", sink, 0),
            ("FR", sink, 1),
            ("C", sink, 2),
            ("LFE", sink, 3),
            ("SL", sink, 4),
        ])
        .await;
    let error = daemon
        .conflict("/placement/measure", json!({ "place": "right" }))
        .await;
    assert!(error.contains("calibrate first"), "{error}");
    let nothing = daemon.get("/placement").await;
    assert_eq!(nothing["run"]["state"], "idle");
    assert_eq!(nothing["output"], Value::Null);

    daemon.calibrate(&["FL", "FR", "C", "LFE"]).await;
    let seat = daemon.get("/placement").await;
    assert_eq!(seat["places"], json!(["seat"]), "the calibration did that");
    assert_eq!(seat["output"], sink);
    assert_eq!(seat["compared"], json!(["FL", "FR", "C"]));
    assert_eq!(speaker(&seat, "FL")["distance_m"], Value::Null, "{seat}");
    for (id, why) in [("LFE", "too low"), ("SL", "left it out")] {
        let problem = speaker(&seat, id)["problem"].as_str().unwrap();
        assert!(problem.contains(why), "{id}: {problem}");
    }
    let nothing = json!({ "speakers": ["FL"] });
    daemon.conflict("/placement/apply", nothing).await;

    // The simulated right speaker is 7 ms away: 2.4 m.
    let (code, _) = daemon
        .send(
            "POST",
            "/placement/known",
            Some(json!({ "speaker_id": "LFE", "distance_m": 2.4 })),
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let known = json!({ "speaker_id": "FR", "distance_m": 2.4 });
    let far = daemon.post("/placement/known", known).await;
    for (id, metres) in [("FL", 1.72), ("FR", 2.4), ("C", 3.09)] {
        near(&speaker(&far, id)["distance_m"], metres, 0.05);
        assert_eq!(speaker(&far, id)["azimuth"], Value::Null);
    }

    // Nothing else goes on while it listens; stopped, nothing is lost.
    let started = daemon
        .post("/placement/measure", json!({ "place": "right" }))
        .await;
    assert_eq!(started["run"]["running"], true);
    assert_eq!(started["place"], "right");
    assert_eq!(started["run"]["speakers"], json!(["FL", "FR", "C"]));
    daemon.conflict("/calibration/start", json!({})).await;
    daemon
        .conflict("/layout", json!({ "preset": "stereo" }))
        .await;
    daemon
        .conflict("/placement/apply", json!({ "speakers": ["FL"] }))
        .await;
    daemon.post("/placement/cancel", json!({})).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    let cancelled = loop {
        let view = daemon.get("/placement").await;
        if view["run"]["state"] == "cancelled" {
            break view;
        }
        assert!(Instant::now() < deadline, "{view}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(cancelled["places"], json!(["seat"]));

    daemon.listen_from("right").await;
    let found = daemon.listen_from("front").await;
    assert_eq!(found["places"], json!(["seat", "right", "front"]));
    assert_eq!(found["problem"], Value::Null, "{found}");
    for (id, azimuth) in [("FL", -37.0), ("FR", 26.0), ("C", 3.0)] {
        near(&speaker(&found, id)["azimuth"], azimuth, 5.0);
        assert!(speaker(&found, id)["azimuth_within"].as_f64().unwrap() < 10.0);
        near(&speaker(&found, id)["distance_m"], far_of(&far, id), 0.001);
    }

    // Still where they were, until told; then in the saved layout too.
    let before = daemon.get("/layout").await;
    assert_eq!(speaker(&before, "FL")["azimuth"], -30.0);
    let routes = daemon.get("/routing").await;
    let use_two = json!({ "speakers": ["FL", "FR"], "directions": false });
    daemon.post("/placement/apply", use_two).await;
    let after = daemon.get("/layout").await;
    near(&speaker(&after, "FL")["distance"], 1.72, 0.05);
    assert_eq!(speaker(&after, "FL")["azimuth"], -30.0);
    assert_eq!(speaker(&after, "C"), speaker(&before, "C"));
    assert_eq!(daemon.get("/layouts/den").await["active"], true);
    assert_eq!(
        speaker(&daemon.get("/layouts/den").await, "FL"),
        speaker(&after, "FL")
    );
    assert_eq!(daemon.get("/routing").await, routes);

    assert_eq!(daemon.get("/placement").await["can_undo"], true);
    daemon.post("/placement/undo", json!({})).await;
    assert_eq!(daemon.get("/layout").await, before);
    assert_eq!(daemon.get("/placement").await["can_undo"], false);
    daemon.conflict("/placement/undo", json!({})).await;

    let all = json!({ "speakers": ["FL", "FR", "C"] });
    daemon.post("/placement/apply", all).await;
    let after = daemon.get("/layout").await;
    near(&speaker(&after, "FL")["azimuth"], -37.0, 5.0);
    // The user's own change isn't undone.
    let own = json!({ "name": "Den", "preset": "stereo" });
    daemon.send("PUT", "/layouts/den", Some(own)).await;
    assert_eq!(daemon.get("/placement").await["can_undo"], false);
    daemon.conflict("/placement/undo", json!({})).await;
}

fn far_of(view: &Value, id: &str) -> f64 {
    speaker(view, id)["distance_m"].as_f64().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_compares_only_speakers_of_one_output() {
    let daemon = Daemon::start().await;
    daemon.post("/layout", json!({ "preset": "3.0" })).await;
    daemon
        .wire(&[("FL", "null:4", 0), ("C", "null:6", 0), ("FR", "null:4", 1)])
        .await;
    daemon.calibrate(&["FL", "FR", "C"]).await;

    let view = daemon.get("/placement").await;
    assert_eq!(view["output"], "null:4");
    let problem = speaker(&view, "C")["problem"].as_str().unwrap();
    assert!(problem.contains("another output"), "{problem}");
    // With two outputs, the calibration's own timing isn't exact enough.
    assert_eq!(view["places"], json!([]));
    let known = json!({ "speaker_id": "FL", "distance_m": 1.72 });
    let far = daemon.post("/placement/known", known).await;
    assert_eq!(speaker(&far, "FR")["distance_m"], Value::Null);
    let seat = daemon.listen_from("seat").await;
    near(&speaker(&seat, "FR")["distance_m"], 2.4, 0.05);
    assert_eq!(speaker(&seat, "C")["distance_m"], Value::Null);

    // A new calibration starts over.
    daemon.calibrate(&["FL"]).await;
    let view = daemon.get("/placement").await;
    assert_eq!(view["places"], json!(["seat"]));
    assert_eq!(view["known"], Value::Null);
    let error = daemon
        .conflict("/placement/measure", json!({ "place": "right" }))
        .await;
    assert!(error.contains("at least two speakers"), "{error}");
}
