// SPDX-License-Identifier: Apache-2.0

//! Calibrating with the microphone of a phone, over a real WebSocket. The
//! phone is a simulated one in a simulated room: its clock has nothing to do
//! with the daemon's and runs at another rate, and what it sends comes in
//! fits and starts.

use std::f64::consts::PI;
use std::net::SocketAddr;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::routing::{get, post};
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use tower::util::ServiceExt;

use audio_ninja_daemon::audio_engine::{AudioEngineHandle, OutputTap};
use audio_ninja_daemon::{api, layouts, phone_mic, placement, AppState, OutputKind};

const RATE: f64 = 48_000.0;
type Ws = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

struct Daemon {
    addr: SocketAddr,
    state: AppState,
    app: Router,
}

impl Daemon {
    async fn start() -> Self {
        let state = AppState::new(OutputKind::Null);
        let app = Router::new()
            .route("/layout", post(api::set_layout))
            .route("/layouts", get(layouts::list_layouts))
            .route("/calibration/start", post(api::calibration_start))
            .route("/calibration/status", get(api::calibration_status))
            .route("/calibration/cancel", post(api::calibration_cancel))
            .route("/calibration/microphone", get(phone_mic::connect))
            .route("/placement", get(placement::view))
            .route("/placement/measure", post(placement::measure))
            .with_state(state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let served = app.clone();
        tokio::spawn(async move { axum::serve(listener, served).await.unwrap() });
        let daemon = Self { addr, state, app };
        daemon.post("/layout", json!({ "preset": "stereo" })).await;
        daemon
    }

    async fn send(&self, method: &str, uri: &str, body: Value) -> Value {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let answer = self.app.clone().oneshot(request).await.unwrap();
        let bytes = axum::body::to_bytes(answer.into_body(), usize::MAX);
        serde_json::from_slice(&bytes.await.unwrap()).unwrap_or(Value::Null)
    }

    async fn post(&self, uri: &str, body: Value) -> Value {
        let answer = self.send("POST", uri, body).await;
        assert!(answer["error"].is_null(), "{uri}: {answer}");
        answer
    }

    async fn calibrate(&self, phone: &str) {
        let body = json!({ "input_device": phone, "sweep_seconds": 1.0, "repeats": 1 });
        self.post("/calibration/start", body).await;
    }

    async fn ended(&self, uri: &str, run: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let status = self.send("GET", uri, Value::Null).await;
            let status = status.pointer(run).unwrap().clone();
            if status["running"] == false {
                return status;
            }
            assert!(Instant::now() < deadline, "never ends: {status}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn calibrated(&self) -> Value {
        self.ended("/calibration/status", "").await
    }
}

/// The phone, and how it hears the two speakers.
#[derive(Clone)]
struct Phone {
    id: &'static str,
    /// Of each channel: when it is heard, in ms, and how loud, in dB.
    hears: [(f64, f64); 2],
    /// What its clock says when the daemon's begins.
    clock_ns: i64,
    /// How much faster than the daemon's its recording runs.
    ppm: f64,
    /// How far off the time of a message can be.
    jitter_ms: f64,
    /// After so many seconds, it loses 30 ms.
    hole_at_s: Option<f64>,
    /// After so many seconds, it is gone.
    gone_at_s: Option<f64>,
    response: Value,
    /// It hears nothing at all, not even its own noise.
    deaf: bool,
}

impl Default for Phone {
    fn default() -> Self {
        Self {
            id: "phone-test",
            hears: [(6.3, 0.0), (9.1, -4.0)],
            clock_ns: 812_345_678_901_234,
            ppm: 0.0,
            jitter_ms: 0.0,
            hole_at_s: None,
            gone_at_s: None,
            response: json!([]),
            deaf: false,
        }
    }
}

/// Samples on each side that one between them is made of.
const HALF: usize = 24;
/// Places between two samples that are told apart.
const PLACES: usize = 4096;

/// What each sample counts for, by place. Worked out once: a slow computer
/// has to hear as fast as the daemon plays.
fn weights() -> &'static [[f32; 2 * HALF]] {
    static WEIGHTS: OnceLock<Vec<[f32; 2 * HALF]>> = OnceLock::new();
    WEIGHTS.get_or_init(|| {
        let of = |place: usize, i: usize| {
            let t = place as f64 / PLACES as f64 + HALF as f64 - 1.0 - i as f64;
            let sinc = if t.abs() < 1e-9 {
                1.0
            } else {
                (PI * t).sin() / (PI * t)
            };
            (sinc * (0.5 + 0.5 * (PI * t / HALF as f64).cos())) as f32
        };
        (0..=PLACES)
            .map(|place| std::array::from_fn(|i| of(place, i)))
            .collect()
    })
}

/// `x` at a place between its samples, and nothing where it has none.
fn between(x: &[f32], at: f64) -> f64 {
    let first = at.floor() - (HALF - 1) as f64;
    if first < 0.0 {
        return 0.0;
    }
    let Some(x) = x.get(first as usize..first as usize + 2 * HALF) else {
        return 0.0;
    };
    let weights = &weights()[((at - at.floor()) * PLACES as f64).round() as usize];
    x.iter().zip(weights).map(|(x, w)| x * w).sum::<f32>() as f64
}

impl Phone {
    /// Connects, and answers the daemon until that is gone.
    async fn offer(self, daemon: &Daemon) {
        let url = format!("ws://{}/calibration/microphone", daemon.addr);
        let (mut ws, _) = connect_async(url).await.unwrap();
        let hello = json!({ "type": "hello", "id": self.id, "name": "Test" });
        ws.send(Message::text(hello.to_string())).await.unwrap();
        assert_eq!(next(&mut ws).await["type"], "ready");
        let audio = daemon.state.engine.read().await.audio();
        tokio::spawn(async move {
            loop {
                let order = next(&mut ws).await;
                if order["type"] != "record" {
                    continue;
                }
                assert_eq!(order["sample_rate"], RATE);
                let run = order["run"].as_u64().unwrap() as u32;
                if !self.record(&mut ws, &audio, run).await {
                    return;
                }
            }
        });
    }

    /// False if it has gone away.
    async fn record(&self, ws: &mut Ws, audio: &AudioEngineHandle, run: u32) -> bool {
        const PART: usize = 960;
        let tap: OutputTap = Default::default();
        audio.set_tap(Some(tap.clone()));
        let mut random = 7u32;
        let mut chance = move || {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as f64 / u32::MAX as f64 * 2.0 - 1.0
        };
        let recording = json!({
            "type": "recording", "run": run, "processed": false, "response": self.response,
        });
        let _ = ws.send(Message::text(recording.to_string())).await;
        // It hears the room before anything plays there.
        let quiet = (0.35 * RATE) as usize;
        let began = Instant::now();
        let mut sent = 0;
        let mut lost = 0;
        let mut stop_at = None;
        loop {
            // Everything that was heard by now, which is more after a pause.
            let due = (began.elapsed().as_secs_f64() * RATE) as usize;
            while sent + PART <= stop_at.unwrap_or(due) {
                let at_s = sent as f64 / RATE;
                if self.gone_at_s.is_some_and(|s| at_s > s) {
                    return false;
                }
                if self.hole_at_s.is_some_and(|s| at_s > s) {
                    lost = (0.03 * RATE) as usize;
                }
                // The daemon's samples may come a little later than they play,
                // and after the last there are no more.
                while tap_len(&tap) > 0
                    && tap_len(&tap) + quiet < sent + lost + PART + 100
                    && stop_at.is_none()
                {
                    let pause = Duration::from_millis(5);
                    if let Ok(order) = tokio::time::timeout(pause, next(ws)).await {
                        stop_at = Some(stopped_at(&order, began));
                    }
                }
                let mut message = run.to_le_bytes().to_vec();
                message.extend((sent as u64).to_le_bytes());
                let heard_s = (sent + lost) as f64 / RATE + chance() * self.jitter_ms / 1e3;
                message.extend((self.clock_ns + (heard_s * 1e9) as i64).to_le_bytes());
                for i in 0..PART {
                    let n = (sent + lost + i) as f64 - quiet as f64;
                    let hiss = 1e-4 * chance();
                    let x = hiss + self.hear(&tap, n / (1.0 + self.ppm * 1e-6));
                    let x = if self.deaf { 0.0 } else { x };
                    message.extend((x as f32).to_le_bytes());
                }
                if ws.send(Message::binary(message)).await.is_err() {
                    return false;
                }
                sent += PART;
            }
            if stop_at.is_some() {
                break;
            }
            // The Wi-Fi is quick at times, and at times it isn't.
            let pause = Duration::from_millis((60.0 + 55.0 * chance()) as u64);
            if let Ok(order) = tokio::time::timeout(pause, next(ws)).await {
                stop_at = Some(stopped_at(&order, began));
            }
        }
        audio.set_tap(None);
        let stopped = json!({ "type": "stopped", "run": run });
        ws.send(Message::text(stopped.to_string())).await.is_ok()
    }

    /// What arrives at sample `n` of the daemon.
    fn hear(&self, tap: &OutputTap, n: f64) -> f64 {
        let data = tap.lock().unwrap();
        let channels = data.sinks.iter().flat_map(|(_, channels)| channels);
        channels
            .zip(self.hears)
            .map(|(x, (ms, db))| between(x, n - ms * RATE / 1e3) * 10f64.powf(db / 20.0))
            .sum()
    }
}

fn stopped_at(order: &Value, began: Instant) -> usize {
    assert_eq!(order["type"], "stop");
    (began.elapsed().as_secs_f64() * RATE) as usize
}

fn tap_len(tap: &OutputTap) -> usize {
    let data = tap.lock().unwrap();
    let mut channels = data.sinks.iter().flat_map(|(_, channels)| channels);
    channels.next().map_or(0, Vec::len)
}

async fn next(ws: &mut Ws) -> Value {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => return serde_json::from_str(&text).unwrap(),
            Some(Ok(Message::Close(_)) | Err(_)) | None => return json!({ "type": "gone" }),
            Some(Ok(_)) => {}
        }
    }
}

fn result<'a>(status: &'a Value, id: &str) -> &'a Value {
    let results = status["results"].as_array().unwrap();
    let found = results.iter().find(|r| r["speaker_id"] == id);
    found.unwrap_or_else(|| panic!("nothing for {id}: {status}"))
}

/// How much later and louder FL is than FR.
fn beside(status: &Value) -> (f64, f64) {
    assert_eq!(status["state"], "done", "{status}");
    let get = |id, what: &str| result(status, id)[what].as_f64().unwrap();
    (
        get("FL", "arrival_ms") - get("FR", "arrival_ms"),
        get("FL", "level_db") - get("FR", "level_db"),
    )
}

/// What the plan asks for: 0.5 ms and 0.5 dB, whatever the phone's clock
/// says, and however what it sends arrives.
async fn recovers(phone: Phone) {
    let daemon = Daemon::start().await;
    let ppm = phone.ppm;
    let [(fl_ms, fl_db), (fr_ms, fr_db)] = phone.hears;
    phone.offer(&daemon).await;
    daemon.calibrate("phone-test").await;
    let status = daemon.calibrated().await;
    let (later, louder) = beside(&status);
    let off = (later - (fl_ms - fr_ms), louder - (fl_db - fr_db));
    println!("{ppm} ppm: {:.4} ms and {:.3} dB off", off.0, off.1);
    assert!(off.0.abs() < 0.5, "{off:?}");
    assert!(off.1.abs() < 0.5, "{off:?}");
    let drift = status["drift_ppm"].as_f64().unwrap();
    assert!((drift - ppm).abs() < 15.0, "{drift}");
    // A phone that says nothing of its microphone.
    let warnings = status["warnings"].to_string();
    assert!(warnings.contains("how its microphone hears"), "{warnings}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_a_phone_whose_clock_is_fast() {
    recovers(Phone {
        ppm: 80.0,
        jitter_ms: 3.0,
        ..Phone::default()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_a_phone_whose_clock_is_slow() {
    recovers(Phone {
        ppm: -80.0,
        jitter_ms: 6.0,
        clock_ns: 5,
        hears: [(21.7, -7.0), (4.2, 0.0)],
        ..Phone::default()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_what_the_maker_says_of_the_microphone_is_used() {
    let daemon = Daemon::start().await;
    // It hears treble 6 dB too loud, and the room has no such thing.
    let response = json!([
        [20, -10],
        [500, 0],
        [1000, 0],
        [2000, 0],
        [4000, 6],
        [20000, 6]
    ]);
    let phone = Phone {
        response,
        ..Phone::default()
    };
    phone.offer(&daemon).await;
    daemon.calibrate("phone-test").await;
    let status = daemon.calibrated().await;
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(status["warnings"], json!([]));
    let response = &result(&status, "FL")["response"];
    let at = |hz: f64| {
        let freqs = response["freqs"].as_array().unwrap();
        let i = freqs.iter().position(|f| f.as_f64().unwrap() >= hz);
        response["db"][i.unwrap()].as_f64().unwrap()
    };
    assert!((at(8_000.0) - at(1_000.0) + 6.0).abs() < 0.5);
    assert!((at(60.0) - at(1_000.0) - 7.0).abs() < 1.0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_a_recording_with_a_hole_is_no_measurement() {
    let daemon = Daemon::start().await;
    let phone = Phone {
        hole_at_s: Some(3.0),
        ..Phone::default()
    };
    phone.offer(&daemon).await;
    daemon.calibrate("phone-test").await;
    let status = daemon.calibrated().await;
    assert_eq!(status["state"], "failed");
    let error = status["error"].as_str().unwrap();
    assert!(
        error.starts_with("the phone lost a part of the recording"),
        "{error}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_a_microphone_that_is_switched_off() {
    let daemon = Daemon::start().await;
    let phone = Phone {
        deaf: true,
        ..Phone::default()
    };
    phone.offer(&daemon).await;
    daemon.calibrate("phone-test").await;
    let error = daemon.calibrated().await["error"].to_string();
    assert!(error.contains("switched off"), "{error}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_a_phone_that_goes_away_or_was_never_there() {
    let daemon = Daemon::start().await;
    daemon.calibrate("phone-test").await;
    let error = daemon.calibrated().await["error"].to_string();
    assert!(error.contains("isn't connected"), "{error}");

    let phone = Phone {
        gone_at_s: Some(1.0),
        ..Phone::default()
    };
    phone.offer(&daemon).await;
    daemon.calibrate("phone-test").await;
    let error = daemon.calibrated().await["error"].to_string();
    assert!(error.contains("has stopped listening"), "{error}");
    assert!(daemon.state.phones.ids().is_empty());

    // Cancelled, the phone hears of it, and listens again the next time.
    Phone::default().offer(&daemon).await;
    daemon.calibrate("phone-test").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    daemon.post("/calibration/cancel", Value::Null).await;
    assert_eq!(daemon.calibrated().await["state"], "cancelled");
    daemon.calibrate("phone-test").await;
    assert_eq!(daemon.calibrated().await["state"], "done");

    // Somewhere else than at the seat, with the same phone.
    let from = json!({ "place": "right" });
    daemon.post("/placement/measure", from).await;
    let run = daemon.ended("/placement", "/run").await;
    assert_eq!(run["state"], "done", "{run}");
    assert_eq!(run["request"]["input_device"], "phone-test");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_who_may_offer_a_microphone() {
    let daemon = Daemon::start().await;
    let url = format!("ws://{}/calibration/microphone", daemon.addr);
    for hello in [
        json!({ "type": "hello", "id": "UMIK-1", "name": "Mic" }),
        json!({ "type": "hello", "id": "phone-a b", "name": "Mic" }),
        json!({ "type": "stopped", "run": 1 }),
    ] {
        let (mut ws, _) = connect_async(&url).await.unwrap();
        ws.send(Message::text(hello.to_string())).await.unwrap();
        assert_eq!(next(&mut ws).await["type"], "error", "{hello}");
    }
    assert!(daemon.state.phones.ids().is_empty());

    // The same phone again: the newer connection counts.
    let hello = json!({ "type": "hello", "id": "phone-1", "name": "Mic" });
    let (mut old, _) = connect_async(&url).await.unwrap();
    old.send(Message::text(hello.to_string())).await.unwrap();
    assert_eq!(next(&mut old).await["type"], "ready");
    let (mut new, _) = connect_async(&url).await.unwrap();
    new.send(Message::text(hello.to_string())).await.unwrap();
    assert_eq!(next(&mut new).await["type"], "ready");
    assert_eq!(next(&mut old).await["type"], "gone");
    assert_eq!(daemon.state.phones.ids(), ["phone-1"]);
}
