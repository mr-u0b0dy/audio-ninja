// SPDX-License-Identifier: Apache-2.0

//! Less of a hum at the seat, over HTTP and as it happens. The engine plays to
//! no device, and a simulated microphone hears that together with a hum.

#[cfg(feature = "anc")]
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{anti_noise, AppState, OutputKind};

fn app(state: &AppState) -> Router {
    Router::new()
        .route(
            "/api/v1/anti-noise",
            get(anti_noise::get_anti_noise).post(anti_noise::set_anti_noise),
        )
        .with_state(state.clone())
}

async fn answer(state: &AppState, request: Request<Body>) -> (StatusCode, Value) {
    let response = app(state).oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX);
    let bytes = bytes.await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn change(state: &AppState, body: Value) -> (StatusCode, Value) {
    let request = Request::post("/api/v1/anti-noise")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()));
    answer(state, request.unwrap()).await
}

async fn look(state: &AppState) -> Value {
    let request = Request::get("/api/v1/anti-noise").body(Body::empty());
    answer(state, request.unwrap()).await.1
}

#[cfg(feature = "anc")]
/// Look until `there`, for at most `seconds`.
async fn wait(state: &AppState, seconds: u64, there: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        let view = look(state).await;
        if there(&view["status"]) {
            return view;
        }
        assert!(Instant::now() < until, "still {view}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[cfg(not(feature = "anc"))]
#[tokio::test]
async fn a_build_without_it_says_so() {
    let state = AppState::new(OutputKind::Null);
    let view = look(&state).await;
    assert_eq!(
        (&view["available"], &view["enabled"]),
        (&json!(false), &json!(false))
    );
    let (status, body) = change(&state, json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(look(&state).await, view);
}

#[tokio::test]
async fn is_off_after_every_start_and_keeps_its_microphone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[anti_noise]\ninput_device = \"Seat\"\n").unwrap();
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    state.restore().await;
    let view = look(&state).await;
    assert_eq!(view["input_device"], "Seat");
    assert_eq!(view["enabled"], false);
    assert_eq!(view["status"]["state"], "off");

    for (bad, why) in [
        (json!({ "input_device": "no such" }), StatusCode::NOT_FOUND),
        (json!({ "loud": 1 }), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        assert_eq!(change(&state, bad).await.0, why);
    }
    assert_eq!(look(&state).await, view);

    #[cfg(feature = "anc")]
    {
        change(&state, json!({ "enabled": true })).await;
        let next = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
        next.restore().await;
        assert_eq!(look(&next).await, view, "off again");
    }
    change(&state, json!({ "enabled": false, "input_device": "" })).await;
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(!file.contains("anti_noise"), "{file}");
}

#[cfg(feature = "anc")]
mod playing {
    use std::collections::VecDeque;
    use std::f64::consts::TAU;
    use std::sync::{Arc, Mutex};

    use audio_ninja::sink::overlay::Overlay;
    use audio_ninja::sink::time_origin;
    use audio_ninja_daemon::audio_engine::AudioEngineHandle;
    use audio_ninja_daemon::room_noise::{Microphone, MicrophoneFactory};

    use super::*;

    const RATE: u32 = 16_000;
    const OUT_RATE: f64 = 48_000.0;
    const HUM_HZ: f64 = 99.7;
    const LOUD: f64 = 0.01;

    /// Hears what an output plays, and a hum.
    struct Ear {
        output: Arc<Overlay>,
        /// Of each stretch that was played: when, and how loud its channels
        /// arrive together.
        played: VecDeque<(i64, Vec<f32>)>,
        heard_to: u64,
        began: Instant,
        /// The loudest that the speakers played.
        loudest: Arc<Mutex<f32>>,
    }

    impl Ear {
        /// What both channels play at `ns`.
        fn speakers(&self, ns: f64) -> f64 {
            let place = |from: i64| (ns - from as f64) / 1e9 * OUT_RATE;
            let after = self.played.partition_point(|p| p.0 as f64 <= ns);
            let Some((from, samples)) = after.checked_sub(1).map(|i| &self.played[i]) else {
                return 0.0;
            };
            let at = place(*from) as usize * 2;
            samples
                .get(at..at + 2)
                .map_or(0.0, |s| f64::from(0.4 * s[0] + 0.3 * s[1]))
        }
    }

    impl Microphone for Ear {
        fn name(&self) -> String {
            "Microphone at the seat".into()
        }

        fn sample_rate(&self) -> u32 {
            RATE
        }

        fn read(&mut self) -> Result<Vec<f32>, String> {
            for (ns, samples) in self.output.recorded() {
                let mut loudest = self.loudest.lock().unwrap();
                *loudest = samples.iter().fold(*loudest, |m, x| m.max(x.abs()));
                self.played.push_back((ns, samples));
            }
            while self.played.len() > 400 {
                self.played.pop_front();
            }
            // It is 60 ms late, so that what was played by then is known.
            const BLOCK: u64 = 160;
            let mut heard = Vec::new();
            loop {
                let end = (self.heard_to + BLOCK) as f64 / f64::from(RATE);
                if self.began.elapsed().as_secs_f64() < end + 0.06 {
                    return Ok(heard);
                }
                let origin = self.began.duration_since(time_origin()).as_nanos() as f64;
                for i in self.heard_to..self.heard_to + BLOCK {
                    let t = i as f64 / f64::from(RATE);
                    let hum = LOUD * (TAU * HUM_HZ * t).sin();
                    // 7 ms from the speakers.
                    let speakers = self.speakers(origin + t * 1e9 - 7e6);
                    heard.push((hum + speakers) as f32);
                }
                self.heard_to += BLOCK;
            }
        }
    }

    fn microphones(audio: AudioEngineHandle, loudest: Arc<Mutex<f32>>) -> MicrophoneFactory {
        Arc::new(move |_| {
            let wired = audio.wired_speakers().map_err(|e| e.to_string())?;
            Ok(Box::new(Ear {
                output: wired[0].overlay.clone(),
                played: VecDeque::new(),
                heard_to: 0,
                began: Instant::now(),
                loudest: loudest.clone(),
            }) as Box<dyn Microphone>)
        })
    }

    async fn engine<T: Send + 'static>(
        state: &AppState,
        f: impl FnOnce(AudioEngineHandle) -> T + Send + 'static,
    ) -> T {
        let audio = state.engine.read().await.audio();
        tokio::task::spawn_blocking(move || f(audio)).await.unwrap()
    }

    fn write_silence(path: &std::path::Path) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(path, spec).unwrap();
        (0..48_000 * 2 * 20).for_each(|_| wav.write_sample(0i16).unwrap());
        wav.finalize().unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_hum_gets_quieter_until_something_plays() {
        let state = AppState::new(OutputKind::Null);
        let audio = state.engine.read().await.audio();
        let loudest = Arc::new(Mutex::new(0.0));
        let state = state.with_microphones(microphones(audio, loudest.clone()));

        let (status, view) = change(&state, json!({ "enabled": true })).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        assert_eq!(view["enabled"], true);
        wait(&state, 10, |s| {
            s["listening_to"] == "Microphone at the seat"
        })
        .await;
        assert_eq!(*loudest.lock().unwrap(), 0.0, "it only listens");
        let view = wait(&state, 20, |s| s["state"] == "measuring").await;
        let hz = view["status"]["tones"][0]["hz"].as_f64().unwrap();
        assert!((hz - HUM_HZ).abs() < 0.05, "{view}");
        wait(&state, 60, |s| s["state"] == "cancelling").await;
        let view = wait(&state, 60, |s| {
            s["tones"][0]["quieter_db"].as_f64() > Some(15.0)
        });
        let view = view.await;
        assert_eq!(view["status"]["speakers"], json!(["Left", "Right"]));
        let loud = *loudest.lock().unwrap();
        assert!((0.005..0.125).contains(&loud), "{loud}");

        // Music, which is silence here, is never mixed with it.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("silence.wav");
        write_silence(&path);
        let silent = engine(&state, |audio| {
            let output = audio.wired_speakers().unwrap()[0].overlay.clone();
            audio.load(path).unwrap();
            audio.play().unwrap();
            let began = Instant::now();
            while output.is_heard() {
                assert!(began.elapsed() < Duration::from_secs(1));
                std::thread::sleep(Duration::from_millis(1));
            }
            began.elapsed()
        });
        let silent = silent.await;
        println!("silent after {silent:?}");
        // 60 ms, and what a busy computer adds.
        assert!(silent < Duration::from_millis(300), "{silent:?}");
        let view = wait(&state, 2, |s| s["state"] == "paused").await;
        assert_eq!(view["status"]["problem"], "something plays");
        assert_eq!(view["status"]["listening_to"], Value::Null);

        // It begins again by itself, and ends when it is turned off.
        engine(&state, |audio| audio.stop()).await;
        wait(&state, 10, |s| s["state"] == "listening").await;
        let (_, view) = change(&state, json!({ "enabled": false })).await;
        assert_eq!(view["enabled"], false);
        assert_eq!(view["status"]["state"], "off");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn says_why_it_cannot_listen() {
        let state = AppState::new(OutputKind::Null);
        let broken: MicrophoneFactory = Arc::new(|_| Err("no microphone found".into()));
        let state = state.with_microphones(broken);
        change(&state, json!({ "enabled": true })).await;
        let view = wait(&state, 10, |s| s["state"] == "unavailable").await;
        assert_eq!(view["status"]["problem"], "no microphone found");
    }
}
