// SPDX-License-Identifier: Apache-2.0

//! Network speakers that ask for a stereo mix, a headphone mix or a channel,
//! end to end: the engine feeds them next to the room, which does not notice.
//! In its own test binary, and one test, because the speaker server is
//! installed process-wide.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::bass::{BassSettings, SpeakerBass, SpeakerSize};
use audio_ninja::clock::Clock;
use audio_ninja::listener::{ListenerRequest, RenderMode};
use audio_ninja::sink::rtp::{self, RtpServer};
use audio_ninja::sink::SinkCodec;
use audio_ninja::speaker::{Speaker, SpeakerConfig};
use audio_ninja::speaker_proto::{self as proto, Control, MediaPacket, Payload};
use audio_ninja_daemon::audio_engine::{OutputTap, PlayState, SignalPlan};
use audio_ninja_daemon::{api, streams, AppState, OutputKind};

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

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out: {what}");
}

const HZ: f32 = 500.0;

/// A 500 Hz tone on the left only.
fn left_tone(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let path = dir.path().join("left.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(48_000 * 30) {
        let s = 0.2 * (std::f32::consts::TAU * HZ * i as f32 / 48000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(0.0f32).unwrap();
    }
    w.finalize().unwrap();
    path
}

/// A speaker that says hello and keeps every packet. Its hello is raw JSON,
/// so it can be one from before modes.
struct Client {
    socket: Arc<tokio::net::UdpSocket>,
    id: String,
    packets: Arc<Mutex<Vec<MediaPacket>>>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Client {
    async fn start(server: std::net::SocketAddr, id: &str, more: &str) -> Self {
        let socket = Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        socket.connect(server).await.unwrap();
        let hello = format!("ANSP\u{1}\u{0}{{\"type\":\"hello\",\"id\":\"{id}\"{more}}}");
        let packets = Arc::new(Mutex::new(Vec::new()));
        let hellos = {
            let socket = socket.clone();
            tokio::spawn(async move {
                loop {
                    let _ = socket.send(hello.as_bytes()).await;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            })
        };
        let keep = {
            let (socket, packets) = (socket.clone(), packets.clone());
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = socket.recv(&mut buf).await {
                    if let Ok(p) = MediaPacket::decode(&buf[..n]) {
                        packets.lock().unwrap().push(p);
                    }
                }
            })
        };
        Self {
            socket,
            id: id.into(),
            packets,
            tasks: vec![hellos, keep],
        }
    }

    fn heard(&self) -> usize {
        self.packets.lock().unwrap().len()
    }

    /// Peak of each channel over the next few hundred ms, once packets come.
    async fn levels(&self) -> Vec<f32> {
        // What was under way when the caller changed something.
        tokio::time::sleep(Duration::from_millis(400)).await;
        self.packets.lock().unwrap().clear();
        until("packets", || self.heard() > 40).await;
        let packets = self.packets.lock().unwrap();
        let channels = packets[0].payload.channels();
        let mut peaks = vec![0.0f32; channels];
        for p in packets.iter() {
            assert_eq!(p.payload.channels(), channels);
            let (Payload::Pcm(s) | Payload::PcmStereo(s)) = &p.payload else {
                panic!("{:?}", p.payload)
            };
            for (i, &x) in s.iter().enumerate() {
                let peak = &mut peaks[i % channels];
                *peak = peak.max(proto::from_l16(x).abs());
            }
        }
        peaks
    }

    async fn leave(mut self) {
        self.tasks.drain(..).for_each(|t| t.abort());
        let bye = proto::encode_control(&Control::Bye {
            id: self.id.clone(),
        });
        self.socket.send(&bye).await.unwrap();
    }
}

/// The tone in `x` never jumps: no block was lost, repeated or cut.
fn assert_smooth(x: &[f32], what: &str) {
    let start = x.iter().position(|v| *v != 0.0).expect("some audio");
    let step = std::f32::consts::TAU * HZ / 48_000.0;
    for (i, w) in x[start..].windows(3).enumerate() {
        // A sine: x[n+1] = 2 cos(step) x[n] - x[n-1].
        let due = 2.0 * step.cos() * w[1] - w[0];
        assert!((w[2] - due).abs() < 1e-3, "{what}: a jump at frame {i}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_speakers_hear_what_they_ask_for() {
    let state = AppState::new(OutputKind::Null);
    let audio = state.engine.read().await.audio();
    let clock = audio.clock();
    let ts = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let ts_port = ts.local_addr().unwrap().port();
    tokio::spawn(audio_ninja::timesync::serve(ts, clock.clone()));
    let server = RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock, ts_port).unwrap();
    let addr = server.local_addr().unwrap();
    assert!(rtp::install(server.clone()).is_ok());
    tokio::spawn(server.clone().serve());

    let app = Router::new()
        .route("/api/v1/layout", post(api::set_layout))
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/zones", post(streams::set_zones))
        .route("/api/v1/routing", post(api::set_routing))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .with_state(state);
    let set = |uri: &'static str, body: Value| {
        let app = app.clone();
        async move { send(&app, "POST", uri, Some(body)).await }
    };
    let (code, _) = set("/api/v1/layout", json!({"preset": "5.1"})).await;
    assert_eq!(code, StatusCode::OK);
    let dir = tempfile::tempdir().unwrap();
    let path = left_tone(&dir);
    let (code, _) = set(
        "/api/v1/transport/load-file",
        json!({"file_path": path.to_string_lossy()}),
    )
    .await;
    assert_eq!(code, StatusCode::OK);

    // The front left is small, with a high crossover so that the tone feels
    // it. Its filter has to run on when listeners come and go.
    let small = BassSettings {
        speakers: vec![SpeakerBass {
            speaker_id: "FL".into(),
            size: SpeakerSize::Small,
            crossover_hz: 200.0,
        }],
        ..Default::default()
    };
    let a = audio.clone();
    tokio::task::spawn_blocking(move || a.set_bass(small))
        .await
        .unwrap()
        .unwrap();

    // The room plays on its own.
    let tap = OutputTap::default();
    audio.set_tap(Some(tap.clone()));
    let play = || {
        let audio = audio.clone();
        async move {
            tokio::task::spawn_blocking(move || audio.play())
                .await
                .unwrap()
        }
    };
    play().await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(audio.snapshot().listeners.is_empty());

    // Headphones join while it plays: left louder than right, but heard on
    // both sides, as a speaker in a room is (the head hardly shades 500 Hz).
    let phone = Client::start(addr, "phone", r#","name":"Phone","mode":"binaural""#).await;
    let l = phone.levels().await;
    assert_eq!(l.len(), 2);
    assert!(l[0] > 0.05 && l[1] > 0.02 && l[0] > 1.05 * l[1], "{l:?}");

    // A second listener: the plain stereo mix has nothing on the right. A
    // third turned around hears it there.
    let den = Client::start(addr, "den", r#","mode":"stereo_zone""#).await;
    let back = Client::start(addr, "back", r#","mode":"stereo_zone","facing":180"#).await;
    let l = den.levels().await;
    assert!((l[0] - 0.2).abs() < 0.01 && l[1] == 0.0, "{l:?}");
    let l = back.levels().await;
    assert!(l[0] == 0.0 && l[1] > 0.1, "{l:?}");

    // One asks for a speaker's channel, one for a speaker there is not.
    let c = Client::start(addr, "one", r#","mode":"channel:FL""#).await;
    let none = Client::start(addr, "none", r#","mode":"channel:TFL""#).await;
    let l = c.levels().await;
    assert!(l.len() == 1 && (l[0] - 0.2).abs() < 0.01, "{l:?}");
    assert_eq!(none.levels().await, [0.0]);

    // A subwoofer on the network gets what bass management has for it: the
    // tone 32 dB down. The stereo mix keeps the whole tone.
    assert_eq!(audio.snapshot().bass.plays_on, ["FR"]);
    let sub = Client::start(addr, "sub", r#","mode":"channel:LFE""#).await;
    let l = sub.levels().await;
    assert!(l.len() == 1 && (l[0] - 0.005).abs() < 0.001, "{l:?}");
    assert_eq!(audio.snapshot().bass.plays_on, ["LFE"]);
    let l = den.levels().await;
    assert!((l[0] - 0.2).abs() < 0.001 && l[1] == 0.0, "{l:?}");
    sub.leave().await;

    // The API lists them apart from the room's outputs.
    let (_, v) = send(&app, "GET", "/api/v1/sinks", None).await;
    let active: Vec<_> = v["active"].as_array().unwrap().iter().collect();
    assert_eq!(active.len(), 1, "{v}");
    let listener = |id: &str| {
        let all = v["listeners"].as_array().unwrap();
        all.iter().find(|l| l["id"] == id).cloned().unwrap()
    };
    let l = listener("rtp:phone");
    assert_eq!(
        (&l["name"], &l["mode"], &l["facing"], &l["problem"]),
        (&json!("Phone"), &json!("binaural"), &json!(0), &Value::Null)
    );
    assert_eq!(listener("rtp:back")["facing"], 180);
    assert_eq!(listener("rtp:one")["problem"], Value::Null);
    assert_eq!(
        listener("rtp:none")["problem"],
        "speaker TFL is not in the layout"
    );
    let sink = |id: &str| {
        let all = v["sinks"].as_array().unwrap();
        all.iter().find(|s| s["id"] == id).cloned().unwrap()
    };
    assert_eq!(sink("rtp:den")["capabilities"]["stereo_zone"], true);
    assert_eq!(sink("rtp:phone")["capabilities"]["stereo_zone"], false);
    assert_eq!(
        sink("rtp:phone")["capabilities"]["discrete_channels"],
        false
    );

    // A mix is no room speaker and needs no zone.
    let to_phone = json!({"routes": [{"speaker_id": "FL", "sink_id": "rtp:phone", "channel": 0}]});
    let (code, v) = set("/api/v1/routing", to_phone).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");
    assert!(v["error"].as_str().unwrap().contains("asked for a mix"));
    let (code, v) = set("/api/v1/zones", json!({"zones": ["rtp:den"]})).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");

    // They leave, and through all of it the room played on without a jump.
    for gone in [den, back, c, none] {
        gone.leave().await;
    }
    until("listeners to leave", || {
        audio.snapshot().listeners.len() == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    audio.set_tap(None);
    let snap = audio.snapshot();
    assert_eq!(snap.underruns, 0);
    assert_eq!(snap.sinks.len(), 1);
    let room = tap.lock().unwrap().clone();
    assert_eq!(room.sinks.len(), 1);
    assert_smooth(&room.sinks[0].1[0], "the room");

    // Measuring the room is not for headphones.
    audio.pause();
    until("pause", || audio.snapshot().state == PlayState::Paused).await;
    let plan = SignalPlan {
        signal: Arc::new(vec![0.5; 48_000]),
        steps: vec![("FL".into(), 0)],
        total_frames: 96_000,
    };
    let a = audio.clone();
    tokio::task::spawn_blocking(move || a.play_signal(plan))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(phone.levels().await, [0.0, 0.0]);
    let a = audio.clone();
    tokio::task::spawn_blocking(move || a.test_tone(None))
        .await
        .unwrap()
        .unwrap();

    // `phone` comes back as a speaker from before modes and is wired. When it
    // asks for headphones again its route waits; wiring others keeps it.
    phone.leave().await;
    let phone = Client::start(addr, "phone", "").await;
    until("the wired speaker", || {
        audio.snapshot().listeners.is_empty() && server.speakers().len() == 1
    })
    .await;
    let routes = json!({"routes": [
        {"speaker_id": "FR", "sink_id": "null", "channel": 0},
        {"speaker_id": "FL", "sink_id": "rtp:phone", "channel": 0, "trim_db": -6.0},
    ]});
    let (code, v) = set("/api/v1/routing", routes.clone()).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    play().await.unwrap();
    let l = phone.levels().await;
    assert!(l.len() == 1 && (l[0] - 0.1).abs() < 0.01, "{l:?}");
    phone.leave().await;
    let phone = Client::start(addr, "phone", r#","mode":"binaural""#).await;
    let l = phone.levels().await;
    assert!(l.len() == 2 && l[0] > 1.05 * l[1], "{l:?}");
    let (code, v) = set("/api/v1/routing", routes).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(audio.snapshot().routes.len(), 2);
    phone.leave().await;

    // Asking for one channel does not undo the wiring.
    let phone = Client::start(addr, "phone", r#","mode":"channel:FR""#).await;
    let l = phone.levels().await;
    assert!(l.len() == 1 && (l[0] - 0.1).abs() < 0.01, "{l:?}");
    let problem = audio.snapshot().listeners[0].problem.clone();
    assert!(problem.as_deref().unwrap().contains("wired to FL"));
    phone.leave().await;

    // The reference speaker on a stereo output, in time, also in the runs
    // after the first and with Opus.
    let speaker = Speaker::start(SpeakerConfig {
        server: addr,
        id: "sofa".into(),
        name: "Sofa".into(),
        output: Some("null:2".into()),
        request: Some(ListenerRequest::new(RenderMode::Binaural)),
    })
    .await
    .unwrap();
    for codec in [SinkCodec::Pcm, SinkCodec::Opus] {
        rtp::installed().unwrap().set_codec("sofa", codec);
        for run in 0..2 {
            audio.pause();
            until("silence", || !speaker.status().playout.playing).await;
            play().await.unwrap();
            until("the speaker", || {
                let p = speaker.status().playout;
                p.playing && p.codec == Some(codec) && p.channels == Some(2)
            })
            .await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            let before = speaker.status().playout;
            tokio::time::sleep(Duration::from_millis(500)).await;
            let st = speaker.status();
            let err = st.playout.sync_error_ms.unwrap();
            assert!(err.abs() < 2.0, "{codec} run {run}: {err} ms, {st:?}");
            assert_eq!(st.playout.corrections, before.corrections, "{st:?}");
            assert_eq!(st.mode.as_deref(), Some("binaural"));
        }
    }
    speaker.stop().await;

    // A listener joins a live input, which holds less than it takes to send
    // ahead: the input starts again once, then plays without gaps.
    let (code, _) = set("/api/v1/routing", json!({"routes": []})).await;
    assert_eq!(code, StatusCode::OK);
    until("nobody listening", || audio.snapshot().listeners.is_empty()).await;
    let (mut writer, input) = audio_ninja::live::channel("test input", 48_000, 2, 30);
    let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let feeding = {
        let alive = alive.clone();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut sent = 0usize;
            while alive.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
                let due = (start.elapsed().as_secs_f64() * 48_000.0) as usize;
                writer.push(&vec![0.2f32; 2 * (due - sent)], 2, |x| x);
                sent = due;
            }
        })
    };
    let a = audio.clone();
    tokio::task::spawn_blocking(move || a.load_live(input))
        .await
        .unwrap()
        .unwrap();
    play().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let den = Client::start(addr, "den", r#","mode":"stereo_zone""#).await;
    let l = den.levels().await;
    assert!((l[0] - 0.2).abs() < 0.01, "{l:?}");
    den.packets.lock().unwrap().clear();
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let packets = den.packets.lock().unwrap().clone();
    assert!(packets.len() > 150, "{} packets of 5 ms", packets.len());
    for w in packets.windows(2) {
        assert_eq!(w[1].sequence, w[0].sequence.wrapping_add(1));
        let step = w[1].pts_ns - w[0].pts_ns;
        let frames = w[0].frames() as i64;
        assert!(
            (step - frames * 1_000_000_000 / 48_000).abs() < 100,
            "{step}"
        );
    }
    let ahead_ms = |client: &Client| {
        let packets = client.packets.lock().unwrap();
        let due = packets.last().map_or(0, |p| p.pts_ns);
        (due - audio.clock().now_ns()) / 1_000_000
    };
    assert!(ahead_ms(&den) > 100, "{} ms ahead", ahead_ms(&den));
    let snap = audio.snapshot();
    assert_eq!(snap.listeners[0].underruns, 0, "{snap:?}");
    assert_eq!(snap.live.unwrap().stats.underflows, 0);

    // Bluetooth headphones on a phone need everything 200 ms earlier.
    let slow = r#","mode":"stereo_zone","latency_ms":200"#;
    let slow = Client::start(addr, "slow", slow).await;
    slow.levels().await;
    until("an earlier start", || ahead_ms(&slow) > 250).await;
    slow.packets.lock().unwrap().clear();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let packets = slow.packets.lock().unwrap().clone();
    assert!(packets.len() > 80, "{} packets of 5 ms", packets.len());
    assert!(packets
        .windows(2)
        .all(|w| w[1].sequence == w[0].sequence.wrapping_add(1)));
    alive.store(false, std::sync::atomic::Ordering::Release);
    feeding.join().unwrap();
}
