// SPDX-License-Identifier: Apache-2.0

//! Playing louder while the room is noisy, over HTTP and as it happens: the
//! engine plays to no device, and a simulated microphone hears it together
//! with noise that this test turns on.

use std::path::Path;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::simulated_mic::{self, RoomNoise};
use audio_ninja_daemon::{room_noise, AppState, OutputKind};

fn app(state: &AppState) -> Router {
    Router::new()
        .route(
            "/api/v1/room-noise",
            get(room_noise::get_room_noise).post(room_noise::set_room_noise),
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
    let request = Request::post("/api/v1/room-noise")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()));
    answer(state, request.unwrap()).await
}

async fn look(state: &AppState) -> Value {
    let request = Request::get("/api/v1/room-noise").body(Body::empty());
    answer(state, request.unwrap()).await.1
}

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

/// A stereo file of soft noise that swells and fades, as music does.
fn write_music(path: &Path, seconds: u32) {
    let mut wav = Vec::new();
    let bytes = 48_000 * seconds * 4;
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    for x in [1u16, 2] {
        wav.extend(x.to_le_bytes());
    }
    wav.extend(48_000u32.to_le_bytes());
    wav.extend((48_000u32 * 4).to_le_bytes());
    for x in [4u16, 16] {
        wav.extend(x.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    let mut random = 1u32;
    let mut soft = [0.0f32; 2];
    for i in 0..48_000 * seconds {
        let t = i as f32 / 48_000.0;
        let loud = 0.6 + 0.4 * (std::f32::consts::TAU * (t / 1.7).fract()).sin();
        for s in &mut soft {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            *s += 0.2 * (random as f32 / u32::MAX as f32 * 2.0 - 1.0 - *s);
            wav.extend(((loud * *s * 0.8 * 32_767.0) as i16).to_le_bytes());
        }
    }
    std::fs::write(path, wav).unwrap();
}

async fn engine<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(audio_ninja_daemon::audio_engine::AudioEngineHandle) -> T + Send + 'static,
) -> T {
    let audio = state.engine.read().await.audio();
    tokio::task::spawn_blocking(move || f(audio)).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn plays_louder_while_the_room_is_noisy() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music.wav");
    write_music(&music, 90);
    let state = AppState::new(OutputKind::Null);
    let audio = state.engine.read().await.audio();
    let noise = RoomNoise::default();
    let state = state.with_microphones(simulated_mic::microphone(audio, noise.clone()));
    engine(&state, |audio| {
        let mut processing = audio.snapshot().processing;
        processing.volume_db = -20.0;
        audio.set_processing(processing);
        audio.load(music).unwrap();
    })
    .await;

    assert_eq!(look(&state).await["status"]["state"], "off");
    let (status, view) = change(&state, json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["status"]["state"], "waiting", "nothing plays");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(look(&state).await["status"]["listening_to"], Value::Null);

    engine(&state, |audio| audio.play().unwrap()).await;
    wait(&state, 5, |s| s["state"] == "learning").await;
    let view = wait(&state, 30, |s| s["state"] == "listening").await;
    let status = &view["status"];
    assert_eq!(status["listening_to"], "Simulated microphone");
    assert_eq!(status["boost_db"], 0.0, "the music is no noise: {view}");
    assert!(
        status["music_above_noise_db"].as_f64().unwrap() > 10.0,
        "{view}"
    );

    let loudest = |audio: audio_ninja_daemon::audio_engine::AudioEngineHandle| {
        let playing = audio.follow();
        let blocks = std::iter::from_fn(|| playing.recv_timeout(Duration::from_secs(2)).ok());
        // Two swells of the music.
        blocks.take(160).fold((0.0f32, 0.0f32), |(peak, boost), p| {
            let samples = p.block.outputs.iter().flat_map(|o| o.channels.concat());
            let peak = samples.fold(peak, |a, x| a.max(x.abs()));
            (peak, p.block.boost_db.max(boost))
        })
    };
    let (before, boost) = engine(&state, loudest).await;
    assert_eq!(boost, 0.0);

    *noise.lock().unwrap() = 0.02;
    wait(&state, 40, |s| s["boost_db"].as_f64().unwrap() > 5.5).await;
    let (after, boost) = engine(&state, loudest).await;
    assert!(boost > 5.4, "{boost}");
    // 6 dB is twice as much.
    assert!((1.6..2.4).contains(&(after / before)), "{after} {before}");

    // Night mode allows half of that.
    engine(&state, |audio| {
        let mut processing = audio.snapshot().processing;
        processing.drc = Some(audio_ninja_daemon::processing::DrcSetting::Music);
        audio.set_processing(processing);
    })
    .await;
    wait(&state, 20, |s| s["boost_db"].as_f64().unwrap() <= 3.0).await;

    // Headphones are in no room.
    engine(&state, |audio| {
        let mut processing = audio.snapshot().processing;
        processing.binaural = true;
        audio.set_processing(processing);
    })
    .await;
    let view = wait(&state, 5, |s| s["state"] == "unavailable").await;
    assert_eq!(view["status"]["boost_db"], 0.0);
    assert!(view["status"]["problem"]
        .as_str()
        .unwrap()
        .contains("headphones"));

    let (_, view) = change(&state, json!({ "enabled": false })).await;
    assert_eq!(view["status"]["state"], "off");
}

#[tokio::test(flavor = "multi_thread")]
async fn is_off_until_asked_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    let view = look(&state).await;
    assert_eq!(view["enabled"], false);
    assert_eq!(
        (&view["most_db"], &view["lift"]),
        (&json!(6.0), &json!("everything"))
    );

    for bad in [
        json!({ "most_db": 40 }),
        json!({ "most_db": 0 }),
        json!({ "input_device": "system" }),
    ] {
        let (status, body) = change(&state, bad).await;
        assert!(status.is_client_error(), "{body}");
    }
    let (status, _) = change(&state, json!({ "input_device": "no such" })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(look(&state).await, view, "nothing has changed");

    let body = json!({ "enabled": true, "lift": "voices", "most_db": 4.0 });
    let (status, _) = change(&state, body).await;
    assert_eq!(status, StatusCode::OK);
    let next = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    next.restore().await;
    let view = look(&next).await;
    assert_eq!(view["enabled"], true);
    assert_eq!(view["lift"], "voices");
    assert_eq!(view["most_db"], 4.0);

    // As it was before, the file has nothing of it.
    let body = json!({ "enabled": false, "lift": "everything", "most_db": 6.0 });
    change(&next, body).await;
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(!file.contains("room_noise"), "{file}");
}

#[tokio::test(flavor = "multi_thread")]
async fn says_why_it_cannot_listen() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music.wav");
    write_music(&music, 5);
    let state = AppState::new(OutputKind::Null);
    let broken: room_noise::MicrophoneFactory =
        std::sync::Arc::new(|_| Err("no microphone found".into()));
    let state = state.with_microphones(broken);
    engine(&state, |audio| {
        audio.load(music).unwrap();
        audio.play().unwrap();
    })
    .await;
    change(&state, json!({ "enabled": true })).await;
    let view = wait(&state, 5, |s| s["state"] == "unavailable").await;
    assert_eq!(view["status"]["problem"], "no microphone found");
}
