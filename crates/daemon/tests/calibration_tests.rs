// SPDX-License-Identifier: Apache-2.0

//! Room calibration over HTTP with null sinks. The "microphone" is a
//! loopback recorder: it taps what the engine writes to each sink channel
//! and plays it through a simulated room (delay, level, a room mode).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::calibration::convolve;
use audio_ninja::dsp::{Biquad, PeqBand};
use audio_ninja::input::{InputError, Recorder};
use audio_ninja_daemon::audio_engine::{AudioEngineHandle, OutputTap, PlayState};
use audio_ninja_daemon::calibrate::RecorderFactory;
use audio_ninja_daemon::{api, AppState, OutputKind};

const SR: u32 = 48_000;

/// Impulse response from (sink id, channel) to the microphone.
type Room = HashMap<(String, usize), Vec<f32>>;

/// A band-limited impulse of `gain_db` after `ms`, optionally through a room mode.
fn path(ms: f64, gain_db: f32, mode: Option<PeqBand>) -> Vec<f32> {
    let len = SR as usize / 2;
    let delay = ms * SR as f64 / 1000.0;
    let gain = 10f32.powf(gain_db / 20.0);
    let mut ir = vec![0.0f32; len];
    let centre = delay.floor() as isize;
    for k in -32..=32isize {
        let i = centre + k;
        if i < 0 || i as usize >= len {
            continue;
        }
        let x = i as f64 - delay;
        let sinc = if x.abs() < 1e-12 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        };
        let window = 0.5 * (1.0 + (std::f64::consts::PI * x / 33.0).cos());
        ir[i as usize] = (sinc * window) as f32 * gain;
    }
    if let Some(band) = mode {
        let mut f = Biquad::peq(&band, SR);
        ir.iter_mut().for_each(|x| *x = f.process(*x));
    }
    ir
}

struct Loopback {
    audio: AudioEngineHandle,
    tap: OutputTap,
    room: Arc<Room>,
}

impl Recorder for Loopback {
    fn sample_rate(&self) -> u32 {
        SR
    }

    fn finish(self: Box<Self>) -> Result<Vec<f32>, InputError> {
        self.audio.set_tap(None);
        let data = self.tap.lock().unwrap().clone();
        let mut mic: Vec<f32> = Vec::new();
        for (sink, channels) in &data.sinks {
            for (ch, samples) in channels.iter().enumerate() {
                let Some(ir) = self.room.get(&(sink.clone(), ch)) else {
                    continue;
                };
                let heard = convolve(samples, ir);
                if mic.len() < heard.len() {
                    mic.resize(heard.len(), 0.0);
                }
                for (m, h) in mic.iter_mut().zip(&heard) {
                    *m += h;
                }
            }
        }
        Ok(mic)
    }
}

fn loopback(audio: AudioEngineHandle, room: Room) -> RecorderFactory {
    let room = Arc::new(room);
    Arc::new(move |_device, _rate| {
        let tap: OutputTap = Arc::new(Mutex::new(Default::default()));
        audio.set_tap(Some(tap.clone()));
        Ok(Box::new(Loopback {
            audio: audio.clone(),
            tap,
            room: room.clone(),
        }) as Box<dyn Recorder>)
    })
}

fn app(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/layout", get(api::get_layout).post(api::set_layout))
        .route(
            "/api/v1/routing",
            get(api::get_routing).post(api::set_routing),
        )
        .route("/api/v1/routing/test-tone", post(api::test_tone))
        .route("/api/v1/calibration/start", post(api::calibration_start))
        .route("/api/v1/calibration/status", get(api::calibration_status))
        .route("/api/v1/calibration/apply", post(api::calibration_apply))
        .route("/api/v1/calibration/cancel", post(api::calibration_cancel))
        .route("/api/v1/calibration/export", get(api::calibration_export))
        .with_state(state)
}

async fn state_with(room: Room) -> AppState {
    let state = AppState::new(OutputKind::Null);
    let audio = state.engine.read().await.audio();
    state.with_recorder(loopback(audio, room))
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

async fn get_text(app: &Router, uri: &str) -> (StatusCode, String, String) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let kind = resp
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, kind, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn set_layout(app: &Router, preset: &str) {
    let (code, body) = send(
        app,
        "POST",
        "/api/v1/layout",
        Some(json!({ "preset": preset })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
}

/// Poll until the run ends; returns the final status.
async fn wait_done(app: &Router) -> Value {
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut saw_progress = false;
    loop {
        let (_, status) = send(app, "GET", "/api/v1/calibration/status", None).await;
        let p = status["progress"].as_f64().unwrap();
        saw_progress |= p > 0.05 && p < 0.9;
        if !status["running"].as_bool().unwrap() {
            if status["state"] == "done" {
                assert!(saw_progress, "progress was never reported mid-run");
            }
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "calibration did not finish: {status}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn result<'a>(status: &'a Value, speaker: &str) -> &'a Value {
    status["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["speaker_id"] == speaker)
        .unwrap_or_else(|| panic!("no result for {speaker}: {status}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_calibration_measures_and_applies_to_routes() {
    let sink = "null:8".to_string();
    let mode = PeqBand {
        freq_hz: 60.0,
        gain_db: 9.0,
        q: 5.0,
    };
    let room = Room::from([
        ((sink.clone(), 0), path(2.0, 0.0, Some(mode))),
        ((sink.clone(), 1), path(4.5, -3.0, None)),
        ((sink.clone(), 2), path(1.0, -1.5, None)),
    ]);
    let app = app(state_with(room).await);
    set_layout(&app, "5.1").await;
    let speakers = ["FL", "FR", "C", "LFE", "SL", "SR"];
    let mut routes: Vec<Value> = speakers
        .iter()
        .enumerate()
        .map(|(ch, id)| json!({ "speaker_id": id, "sink_id": sink, "channel": ch }))
        .collect();
    // Existing corrections must not colour the measurement.
    routes[0]["trim_db"] = json!(-6.0);
    routes[0]["delay_ms"] = json!(1.0);
    routes[0]["peq"] = json!([{ "freq_hz": 1000.0, "gain_db": -6.0, "q": 1.0 }]);
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/routing",
        Some(json!({ "routes": routes })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");

    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/calibration/start",
        Some(json!({ "speakers": ["FL", "FR", "C"], "sweep_seconds": 1.0 })),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body["state"], "measuring");

    let (code, _) = send(&app, "POST", "/api/v1/calibration/start", None).await;
    assert_eq!(code, StatusCode::CONFLICT, "a second run is refused");

    let status = wait_done(&app).await;
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(status["measurements"], 3);
    assert!(status["drift_ppm"].as_f64().unwrap().abs() < 1.0);
    assert!(
        status["warnings"].as_array().unwrap().is_empty(),
        "{status}"
    );

    // Lined up with FR (4.5 ms) and brought down to it (−3 dB).
    for (id, delay, trim) in [("FL", 2.5, -3.0), ("FR", 0.0, 0.0), ("C", 3.5, -1.5)] {
        let r = result(&status, id);
        let got = r["delay_ms"].as_f64().unwrap();
        assert!(
            (got - delay).abs() < 0.05,
            "{id}: delay {got}, expected {delay}"
        );
        let got = r["trim_db"].as_f64().unwrap();
        assert!(
            (got - trim).abs() < 0.5,
            "{id}: trim {got}, expected {trim}"
        );
        assert!(!r["response"]["freqs"].as_array().unwrap().is_empty());
    }
    let fl_peq = result(&status, "FL")["peq"].as_array().unwrap().clone();
    assert!(
        fl_peq
            .iter()
            .any(|b| (54.0..66.0).contains(&b["freq_hz"].as_f64().unwrap())),
        "{fl_peq:?}"
    );

    let (code, kind, yaml) = get_text(&app, "/api/v1/calibration/export").await;
    assert_eq!(code, StatusCode::OK, "{yaml}");
    assert_eq!(kind, "application/yaml");
    assert!(yaml.contains("channels: 8"), "{yaml}");
    assert!(
        yaml.contains("  FL_delay:\n    type: Delay\n    parameters:\n      delay: 2.5"),
        "{yaml}"
    );
    assert!(yaml.contains("description: C\n    channels: [2]"), "{yaml}");
    let (code, _, _) = get_text(&app, "/api/v1/calibration/export?sink=null").await;
    assert_eq!(code, StatusCode::NOT_FOUND, "nothing is routed to null");

    let (code, routing) = send(&app, "POST", "/api/v1/calibration/apply", None).await;
    assert_eq!(code, StatusCode::OK, "{routing}");
    let routes = routing["routes"].as_array().unwrap();
    let route = |id: &str| routes.iter().find(|r| r["speaker_id"] == id).unwrap();
    assert!((route("FL")["delay_ms"].as_f64().unwrap() - 2.5).abs() < 0.05);
    assert!((route("FL")["trim_db"].as_f64().unwrap() + 3.0).abs() < 0.5);
    assert_eq!(route("FL")["peq"].as_array().unwrap(), &fl_peq);
    assert!((route("C")["delay_ms"].as_f64().unwrap() - 3.5).abs() < 0.05);
    // Speakers that were not measured keep their routes.
    assert_eq!(route("SL")["channel"], 4);
    assert!(route("SL").get("peq").is_none());

    let (_, status) = send(&app, "GET", "/api/v1/calibration/status", None).await;
    assert_eq!(status["applied"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_apply_with_auto_routing_wires_the_speakers() {
    let room = Room::from([(("null".to_string(), 0), path(3.0, 0.0, None))]);
    let app = app(state_with(room).await);
    set_layout(&app, "stereo").await;
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/calibration/start",
        Some(json!({ "speakers": ["FL"], "sweep_seconds": 1.0 })),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED, "{body}");
    let status = wait_done(&app).await;
    assert_eq!(status["state"], "done", "{status}");

    let (code, routing) = send(&app, "POST", "/api/v1/calibration/apply", None).await;
    assert_eq!(code, StatusCode::OK, "{routing}");
    assert_eq!(routing["mode"], "manual");
    assert_eq!(
        routing["routes"],
        json!([
            { "speaker_id": "FL", "sink_id": "null", "channel": 0, "trim_db": 0.0, "delay_ms": 0.0 },
            { "speaker_id": "FR", "sink_id": "null", "channel": 1, "trim_db": 0.0, "delay_ms": 0.0 }
        ])
    );
}

/// Settled level of every channel of `sink` while `file` plays from the start.
async fn played_levels(audio: &AudioEngineHandle, sink: &str, file: &std::path::Path) -> Vec<f32> {
    const FRAMES: usize = 8192;
    let (audio, sink, file) = (audio.clone(), sink.to_string(), file.to_path_buf());
    tokio::task::spawn_blocking(move || {
        audio.load(file).unwrap();
        let tap: OutputTap = Default::default();
        audio.set_tap(Some(tap.clone()));
        audio.play().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let levels = loop {
            let levels = tap.lock().unwrap().sinks.iter().find_map(|(id, channels)| {
                (*id == sink && channels.iter().all(|c| c.len() > FRAMES))
                    .then(|| channels.iter().map(|c| c[FRAMES]).collect())
            });
            if let Some(levels) = levels {
                break levels;
            }
            assert!(Instant::now() < deadline, "nothing played on {sink}");
            std::thread::sleep(Duration::from_millis(10));
        };
        audio.set_tap(None);
        audio.stop();
        while audio.snapshot().state == PlayState::Playing {
            std::thread::sleep(Duration::from_millis(5));
        }
        levels
    })
    .await
    .unwrap()
}

/// A 7.1 output has its backs before its sides, a 7.1 layout the other way
/// round. The corrections must land where each speaker was measured.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_apply_and_export_keep_auto_wired_7_1_speakers_in_place() {
    let sink = "null:8";
    let heard = |channel, gain_db| {
        (
            (sink.to_string(), channel),
            path(10.0 - channel as f64, gain_db, None),
        )
    };
    // Channel 4 is the left back, channel 6 the left side.
    let state = state_with(Room::from([heard(4, 0.0), heard(6, -6.0)])).await;
    let audio = state.engine.read().await.audio();
    audio.set_default_sink(sink.into()).unwrap();
    let app = app(state);
    set_layout(&app, "7.1").await;

    // Every channel at a level of its own.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("7.1.wav");
    let spec = hound::WavSpec {
        channels: 8,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&file, spec).unwrap();
    for i in 0..SR as usize * 8 {
        w.write_sample(0.02 * (i % 8 + 1) as f32).unwrap();
    }
    w.finalize().unwrap();
    let before = played_levels(&audio, sink, &file).await;

    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/calibration/start",
        Some(json!({ "speakers": ["SL", "RL"], "sweep_seconds": 1.0 })),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED, "{body}");
    let status = wait_done(&app).await;
    assert_eq!(status["state"], "done", "{status}");
    let trim = result(&status, "RL")["trim_db"].as_f64().unwrap() as f32;
    assert!((trim + 6.0).abs() < 0.5, "the back is the louder: {status}");

    let wired = [
        ("FL", 0),
        ("FR", 1),
        ("C", 2),
        ("LFE", 3),
        ("SL", 6),
        ("SR", 7),
        ("RL", 4),
        ("RR", 5),
    ];
    let (code, _, yaml) = get_text(&app, "/api/v1/calibration/export").await;
    assert_eq!(code, StatusCode::OK, "{yaml}");
    for step in ["SL\n    channels: [6]", "RL\n    channels: [4]"] {
        assert!(yaml.contains(&format!("description: {step}")), "{yaml}");
    }

    let (code, routing) = send(&app, "POST", "/api/v1/calibration/apply", None).await;
    assert_eq!(code, StatusCode::OK, "{routing}");
    let got: Vec<_> = routing["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["speaker_id"].as_str().unwrap(),
                r["channel"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(got, wired);

    // The same sound on the same channels, but for the correction.
    let after = played_levels(&audio, sink, &file).await;
    for (channel, (b, a)) in before.iter().zip(&after).enumerate() {
        let gain = if channel == 4 {
            10f32.powf(trim / 20.0)
        } else {
            1.0
        };
        assert!(
            *b > 0.0 && (a - b * gain).abs() < 1e-3,
            "channel {channel}: {b} before, {a} after"
        );
    }
}

/// Speakers the output has no channel for stay without a route.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_apply_leaves_out_speakers_without_a_channel() {
    let room = Room::from([(("null".to_string(), 0), path(3.0, 0.0, None))]);
    let app = app(state_with(room).await);
    set_layout(&app, "5.1").await;
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/calibration/start",
        Some(json!({ "speakers": ["FL"], "sweep_seconds": 1.0 })),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED, "{body}");
    let status = wait_done(&app).await;
    assert_eq!(status["state"], "done", "{status}");

    let (code, routing) = send(&app, "POST", "/api/v1/calibration/apply", None).await;
    assert_eq!(code, StatusCode::OK, "{routing}");
    let routes = routing["routes"].as_array().unwrap();
    let got: Vec<_> = routes
        .iter()
        .map(|r| (&r["speaker_id"], &r["channel"]))
        .collect();
    assert_eq!(got, [(&json!("FL"), &json!(0)), (&json!("FR"), &json!(1))]);
}

#[tokio::test]
async fn test_calibration_refusals() {
    let app = app(state_with(Room::new()).await);

    let (code, body) = send(&app, "POST", "/api/v1/calibration/start", None).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert!(body["error"].as_str().unwrap().contains("layout"));

    let (code, _) = send(&app, "POST", "/api/v1/calibration/apply", None).await;
    assert_eq!(code, StatusCode::CONFLICT, "nothing to apply yet");
    let (code, _, _) = get_text(&app, "/api/v1/calibration/export").await;
    assert_eq!(code, StatusCode::CONFLICT, "nothing to export yet");
    let (code, _) = send(&app, "POST", "/api/v1/calibration/cancel", None).await;
    assert_eq!(code, StatusCode::CONFLICT, "nothing to cancel");

    set_layout(&app, "stereo").await;
    for (body, needle) in [
        (json!({ "speakers": ["TOP"] }), "TOP"),
        (json!({ "speakers": ["FL", "FL"] }), "twice"),
        (json!({ "sweep_seconds": 0.1 }), "sweep_seconds"),
        (json!({ "level_db": 0.0 }), "level_db"),
    ] {
        let (code, resp) = send(&app, "POST", "/api/v1/calibration/start", Some(body)).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{resp}");
        assert!(resp["error"].as_str().unwrap().contains(needle), "{resp}");
    }
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/calibration/start",
        Some(json!({ "microphone": "x" })),
    )
    .await;
    assert!(code.is_client_error(), "unknown fields are rejected");

    let (_, status) = send(&app, "GET", "/api/v1/calibration/status", None).await;
    assert_eq!(status["state"], "idle");
    assert_eq!(status["running"], false);
    assert_eq!(status["progress"], 0.0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_recorder_failure_is_reported() {
    let state = AppState::new(OutputKind::Null)
        .with_recorder(Arc::new(|_, _| Err("no microphone found".to_string())));
    let app = app(state);
    set_layout(&app, "stereo").await;
    let (code, _) = send(&app, "POST", "/api/v1/calibration/start", None).await;
    assert_eq!(code, StatusCode::ACCEPTED);
    let status = wait_done(&app).await;
    assert_eq!(status["state"], "failed");
    assert!(
        status["error"].as_str().unwrap().contains("no microphone"),
        "{status}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cancel_stops_the_sweeps() {
    let app = app(state_with(Room::new()).await);
    set_layout(&app, "stereo").await;
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/calibration/start",
        Some(json!({ "sweep_seconds": 10.0 })),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (code, _) = send(&app, "POST", "/api/v1/calibration/cancel", None).await;
    assert_eq!(code, StatusCode::OK);
    let started = Instant::now();
    let status = wait_done(&app).await;
    assert_eq!(status["state"], "cancelled");
    assert!(started.elapsed() < Duration::from_secs(2));
    // The speakers are silent again and the tone is free.
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/routing/test-tone",
        Some(json!({ "speaker_id": null })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
}
