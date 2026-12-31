// SPDX-License-Identifier: Apache-2.0

//! Network speakers whose output is slow, goes away or has to be silent, as a
//! phone's do: Bluetooth headphones, headphones that are unplugged, a call.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::listener::{ListenerRequest, RenderMode};
use audio_ninja::sink::rtp::RtpServer;
use audio_ninja::sink::{set_output_settings, OutputSettings, SpeakerSink};
use audio_ninja::speaker::{Speaker, SpeakerConfig, SpeakerStatus};
use audio_ninja::speaker_proto as proto;

const MS: i64 = 1_000_000;
const RATE: u32 = 48_000;

/// A daemon that plays a tone to the headphones `phone`, as the engine does:
/// as far ahead as their sink asks for.
struct Daemon {
    server: Arc<RtpServer>,
    clock: Arc<MonotonicClock>,
    alive: Arc<AtomicBool>,
}

impl Daemon {
    async fn start() -> Self {
        let clock = Arc::new(MonotonicClock::new());
        let ts = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let ts_port = ts.local_addr().unwrap().port();
        tokio::spawn(audio_ninja::timesync::serve(ts, clock.clone()));
        let server =
            RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock.clone(), ts_port).unwrap();
        tokio::spawn(server.clone().serve());
        Self {
            server,
            clock,
            alive: Arc::new(AtomicBool::new(true)),
        }
    }

    fn headphones(&self, output: &str) -> SpeakerConfig {
        SpeakerConfig {
            server: self.server.local_addr().unwrap(),
            id: "phone".into(),
            name: "Phone".into(),
            output: Some(output.into()),
            request: Some(request()),
        }
    }

    fn play(&self) {
        let mut sink = self.server.open_listener("phone", request(), RATE);
        let (clock, alive) = (self.clock.clone(), self.alive.clone());
        std::thread::spawn(move || {
            sink.shared().running.store(true, Ordering::Release);
            let block = [0.25; 480 * 2];
            let mut pts = clock.now_ns() + sink.lead_ns();
            while alive.load(Ordering::Acquire) {
                while clock.now_ns() < pts - sink.lead_ns() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                sink.write_timed(pts, &block);
                pts += 10 * MS;
            }
        });
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
    }
}

fn request() -> ListenerRequest {
    ListenerRequest::facing(RenderMode::Binaural, 0)
}

async fn until(speaker: &Speaker, what: &str, done: impl Fn(&SpeakerStatus) -> bool) {
    for _ in 0..400 {
        if done(&speaker.status()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{what}: {:?}", speaker.status());
}

#[tokio::test]
async fn test_a_slow_speaker_gets_its_audio_earlier() {
    let daemon = Daemon::start().await;
    let sink = daemon.server.open_listener("phone", request(), RATE);
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let to = daemon.server.local_addr().unwrap();
    for (says, lead_ms) in [
        // One that doesn't say, or is quick enough.
        ("", 150),
        (r#","latency_ms":40"#, 150),
        (r#","latency_ms":200"#, 300),
        // More than the room can wait for.
        (r#","latency_ms":60000"#, 450),
    ] {
        let hello = format!(r#"{{"type":"hello","id":"phone"{says}}}"#);
        let hello = [b"ANSP\x01\x00", hello.as_bytes()].concat();
        socket.send_to(&hello, to).await.unwrap();
        let mut buf = [0; proto::MAX_CONTROL_LEN];
        socket.recv(&mut buf).await.unwrap();
        assert_eq!(sink.lead_ns(), lead_ms * MS, "{says}");
    }
}

/// Bluetooth headphones that leave their radio out of the latency they
/// report, as many do: they are taken to need 200 ms.
#[tokio::test]
async fn test_bluetooth_headphones_play_in_time() {
    let output = "null:3";
    let bluetooth = OutputSettings {
        bluetooth: Some(true),
        ..Default::default()
    };
    set_output_settings(output, bluetooth).unwrap();
    let daemon = Daemon::start().await;
    daemon.play();
    let speaker = Speaker::start(daemon.headphones(output)).await.unwrap();
    until(&speaker, "says how slow it is", |s| {
        s.latency_ms == Some(200)
    })
    .await;
    // Once the daemon sends early enough, everything arrives before it has to be
    // handed to the headphones.
    until(&speaker, "plays in time", |s| {
        s.playout.playing && s.playout.sync_error_ms.is_some_and(|e| e.abs() < 5.0)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = speaker.status().playout;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let after = speaker.status().playout;
    assert!(after.packets > before.packets + 50);
    assert_eq!(after.late_packets, before.late_packets);
    assert!(after.sync_error_ms.unwrap().abs() < 5.0, "{after:?}");
    speaker.stop().await;
}

#[tokio::test]
async fn test_an_output_that_goes_away_is_opened_again() {
    let daemon = Daemon::start().await;
    daemon.play();
    let config = daemon.headphones("null:2:leaves");
    let speaker = Speaker::start(config).await.unwrap();
    until(&speaker, "plays", |s| s.playout.playing).await;
    until(&speaker, "plays again", |s| {
        s.reopened >= 2 && s.playout.playing
    })
    .await;
    // The system plays elsewhere now, and the app says so.
    speaker.reopen();
    until(&speaker, "plays there", |s| s.playout.playing).await;
    speaker.stop().await;
}

#[tokio::test]
async fn test_a_muted_speaker_stays_in_time() {
    let daemon = Daemon::start().await;
    daemon.play();
    let speaker = Speaker::start(daemon.headphones("null:4")).await.unwrap();
    until(&speaker, "is heard", |s| s.playout.peak > 0.2).await;
    speaker.set_muted(true);
    until(&speaker, "is silent", |s| s.muted && s.playout.peak == 0.0).await;
    assert!(speaker.status().playout.playing);
    speaker.set_muted(false);
    until(&speaker, "is heard again", |s| s.playout.peak > 0.2).await;
    speaker.stop().await;
}
