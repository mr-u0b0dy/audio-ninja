// SPDX-License-Identifier: Apache-2.0

//! What a network speaker asks to hear, over real sockets: each mode and
//! what goes over the wire for it, speakers and daemons from before modes,
//! and how stereo is played.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use audio_ninja::clock::{Clock, ManualClock, MonotonicClock};
use audio_ninja::listener::{ListenerRequest, RenderMode};
use audio_ninja::sink::rtp::{Listener, RtpServer};
use audio_ninja::sink::{SinkCapabilities, SinkCodec, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use audio_ninja::speaker::{Playout, Speaker, SpeakerConfig};
use audio_ninja::speaker_proto::{self as proto, Control, MediaPacket, Payload};
use tokio::net::UdpSocket;

const MS: i64 = 1_000_000;
const RATE: u32 = 48_000;

async fn rtp_server() -> Arc<RtpServer> {
    let clock = Arc::new(MonotonicClock::new());
    let server = RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock, 1).unwrap();
    tokio::spawn(server.clone().serve());
    server
}

/// A speaker that only says hello and collects packets.
struct Client(UdpSocket);

impl Client {
    async fn connect(server: &RtpServer) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        socket.connect(server.local_addr().unwrap()).await.unwrap();
        Self(socket)
    }

    /// Say hello with this JSON; returns the welcome's `mode`.
    async fn hello(&self, json: &str) -> Option<String> {
        let hello = [b"ANSP\x01\x00", json.as_bytes()].concat();
        self.0.send(&hello).await.unwrap();
        let mut buf = [0u8; 2048];
        let n = tokio::time::timeout(Duration::from_secs(5), self.0.recv(&mut buf))
            .await
            .expect("a welcome")
            .unwrap();
        match proto::decode_control(&buf[..n]).unwrap() {
            Control::Welcome { mode, .. } => mode,
            m => panic!("{m:?}"),
        }
    }

    /// Every packet until none comes for a while; all must fit an MTU.
    async fn collect(&self) -> Vec<MediaPacket> {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) =
            tokio::time::timeout(Duration::from_millis(150), self.0.recv(&mut buf)).await
        {
            let n = n.unwrap();
            assert!(n <= 1400, "{n} bytes");
            out.push(MediaPacket::decode(&buf[..n]).unwrap());
        }
        out
    }
}

fn ids(server: &RtpServer) -> Vec<String> {
    server.listeners().into_iter().map(|l| l.id).collect()
}

/// 1024 frames, left at 0.25 and right at -0.5.
fn stereo_block() -> Vec<f32> {
    [0.25, -0.5].repeat(1024)
}

#[tokio::test]
async fn test_each_mode_is_understood_and_sent() {
    let server = rtp_server().await;
    let c = Client::connect(&server).await;

    // One channel.
    let mode = c
        .hello(r#"{"type":"hello","id":"den","name":"Den","mode":"channel:SL"}"#)
        .await;
    assert_eq!(mode.as_deref(), Some("channel:SL"));
    let sl = ListenerRequest::new(RenderMode::Channel("SL".into()));
    assert_eq!(
        server.listeners(),
        [Listener {
            id: "den".into(),
            name: "Den".into(),
            request: sl.clone()
        }]
    );
    let info = server.probe("den");
    assert_eq!(info.capabilities.max_channels, 1);
    assert!(info.capabilities.discrete_channels && !info.capabilities.stereo_zone);
    let mut sink = server.open_listener("den", sl, RATE);
    assert_eq!(sink.write_timed(MS, &[0.5; 1024]), 1024);
    let got = c.collect().await;
    assert_eq!(got.iter().map(MediaPacket::frames).sum::<usize>(), 1024);
    assert!(got.iter().all(|p| matches!(p.payload, Payload::Pcm(_))));

    // Two channels, for a stereo zone and for headphones.
    for (mode, name, zone) in [
        (RenderMode::StereoZone, "Den (stereo zone)", true),
        (RenderMode::Binaural, "Den (headphones)", false),
    ] {
        let hello = format!(
            r#"{{"type":"hello","id":"den","name":"Den","mode":"{mode}","facing":90,"codecs":["pcm","opus"]}}"#
        );
        assert_eq!(c.hello(&hello).await, Some(mode.to_string()));
        let request = server.request("den").unwrap();
        assert_eq!(request, ListenerRequest::facing(mode, 90));
        let info = server.probe("den");
        assert_eq!((info.name.as_str(), info.channels), (name, 2));
        assert_eq!(info.capabilities.stereo_zone, zone);
        assert!(!info.capabilities.discrete_channels, "no speaker's channel");

        server.set_codec("den", SinkCodec::Pcm);
        let mut sink = server.open_listener("den", request, RATE);
        assert_eq!(sink.channels(), 2);
        assert_eq!(sink.write_timed(1000 * MS, &stereo_block()), 1024, "frames");
        let got = c.collect().await;
        assert_eq!(got.iter().map(MediaPacket::frames).sum::<usize>(), 1024);
        for (i, p) in got.iter().enumerate() {
            let Payload::PcmStereo(s) = &p.payload else {
                panic!("{:?}", p.payload)
            };
            assert_eq!(s[..2], [proto::to_l16(0.25), proto::to_l16(-0.5)]);
            assert_eq!(p.pts_ns, 1000 * MS + i as i64 * 5 * MS, "5 ms each");
            assert_eq!(p.timestamp, got[0].timestamp.wrapping_add(i as u32 * 240));
        }

        server.set_codec("den", SinkCodec::Opus);
        sink.write_timed(2000 * MS, &stereo_block());
        let got = c.collect().await;
        assert_eq!(got.len(), 1);
        assert!(matches!(got[0].payload, Payload::OpusStereo(_)));
        assert_eq!(got[0].frames(), 960);
    }
}

#[tokio::test]
async fn test_a_speaker_from_before_modes_plays_its_channel() {
    let server = rtp_server().await;
    let old = Client::connect(&server).await;
    let mode = old
        .hello(r#"{"type":"hello","id":"old","name":"Old","version":"0.1.0"}"#)
        .await;
    assert_eq!(mode, None);
    assert!(server.listeners().is_empty());
    let mut wired = server.open("old", RATE);
    wired.write_timed(MS, &[0.5; 960]);
    let got = old.collect().await;
    assert_eq!(got.len(), 2);
    assert!(got.iter().all(|p| matches!(p.payload, Payload::Pcm(_))));

    // A mode from a later version costs the mode, not the speaker.
    let mode = old
        .hello(r#"{"type":"hello","id":"old","mode":"ambisonic"}"#)
        .await;
    assert_eq!(mode, None);
    wired.write_timed(20 * MS, &[0.5; 480]);
    assert_eq!(old.collect().await.len(), 1);
}

#[tokio::test]
async fn test_a_mix_replaces_the_wired_channel_while_it_is_asked_for() {
    let server = rtp_server().await;
    let c = Client::connect(&server).await;
    let mut wired = server.open("phone", RATE);
    c.hello(r#"{"type":"hello","id":"phone"}"#).await;
    wired.write_timed(0, &[0.5; 480]);
    assert_eq!(c.collect().await.len(), 1);

    c.hello(r#"{"type":"hello","id":"phone","mode":"binaural"}"#)
        .await;
    assert_eq!(ids(&server), ["phone"]);
    let mut mix = server.open_listener("phone", server.request("phone").unwrap(), RATE);
    assert_eq!(wired.write_timed(0, &[0.5; 480]), 480, "still paced");
    mix.write_timed(0, &stereo_block());
    let got = c.collect().await;
    assert!(!got.is_empty() && got.iter().all(|p| p.payload.channels() == 2));

    // Another mix: the sink for the first one is out of date.
    c.hello(r#"{"type":"hello","id":"phone","mode":"stereo_zone"}"#)
        .await;
    mix.write_timed(0, &stereo_block());
    assert!(c.collect().await.is_empty());

    // Back to the wired channel.
    c.hello(r#"{"type":"hello","id":"phone"}"#).await;
    assert!(server.listeners().is_empty());
    wired.write_timed(0, &[0.5; 480]);
    mix.write_timed(0, &stereo_block());
    let got = c.collect().await;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].payload.channels(), 1);

    // Gone: nobody to render for.
    c.hello(r#"{"type":"hello","id":"phone","mode":"binaural"}"#)
        .await;
    let bye = proto::encode_control(&Control::Bye { id: "phone".into() });
    c.0.send(&bye).await.unwrap();
    for _ in 0..100 {
        if server.listeners().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("still a listener after goodbye");
}

/// `audio-ninja-speaker` with a mode, against a daemon that has it and one
/// that does not.
#[tokio::test]
async fn test_the_speaker_knows_whether_its_mode_was_understood() {
    let config = |server, id: &str| SpeakerConfig {
        server,
        id: id.into(),
        name: String::new(),
        output: Some("null:2".into()),
        request: Some(ListenerRequest::new(RenderMode::Binaural)),
    };
    let server = rtp_server().await;
    let new = Speaker::start(config(server.local_addr().unwrap(), "phone"))
        .await
        .unwrap();

    // From before modes: it reads the hello it knows and answers as it did.
    let daemon = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = daemon.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        loop {
            let (n, from) = daemon.recv_from(&mut buf).await.unwrap();
            let hello: serde_json::Value = serde_json::from_slice(&buf[6..n]).unwrap();
            assert_eq!(hello["type"], "hello");
            let _ = daemon
                .send_to(
                    b"ANSP\x01\x00{\"type\":\"welcome\",\"timesync_port\":1,\"sample_rate\":null}",
                    from,
                )
                .await;
        }
    });
    let old = Speaker::start(config(addr, "phone")).await.unwrap();
    for _ in 0..200 {
        if new.status().connected && old.status().connected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(new.status().connected && old.status().connected);
    assert_eq!(new.status().mode.as_deref(), Some("binaural"));
    assert_eq!(old.status().mode, None);
    assert_eq!(ids(&server), ["phone"]);
    new.stop().await;
    old.stop().await;
}

// ===== Playing stereo =====

type Recorded = Arc<Mutex<Vec<f32>>>;

/// A local output that keeps what it is given.
struct Recorder(SinkInfo, Arc<SinkShared>, Recorded);

impl SpeakerSink for Recorder {
    fn info(&self) -> &SinkInfo {
        &self.0
    }
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn shared(&self) -> &Arc<SinkShared> {
        &self.1
    }
    fn queued_frames(&self) -> usize {
        0
    }
    fn free_frames(&self) -> usize {
        1 << 20
    }
    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        self.2.lock().unwrap().extend_from_slice(samples);
        samples.len() / self.0.channels
    }
}

fn playout(channels: usize) -> (Playout, Arc<ManualClock>, Arc<SinkShared>, Recorded) {
    let info = SinkInfo {
        id: "rec".into(),
        name: "Recorder".into(),
        kind: SinkKind::Null,
        channels,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: channels,
            sample_rates: vec![RATE],
            stereo_zone: false,
        },
        clock_domain: "test".into(),
        is_default: false,
        codec: None,
        local: None,
    };
    let (shared, data) = (Arc::new(SinkShared::default()), Recorded::default());
    let clock = Arc::new(ManualClock::new(0));
    let sink = Recorder(info, shared.clone(), data.clone());
    let p = Playout::new(Box::new(sink), clock.clone() as Arc<dyn Clock>);
    (p, clock, shared, data)
}

fn packet(ssrc: u32, ts: u32, payload: Payload) -> MediaPacket {
    MediaPacket {
        sequence: 0,
        timestamp: ts,
        ssrc,
        marker: false,
        pts_ns: 100 * MS + i64::from(ts) * 1_000_000_000 / i64::from(RATE),
        sample_rate: RATE,
        epoch: 0,
        payload,
    }
}

fn near(got: &[f32], want: &[f32]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn test_stereo_on_outputs_of_any_width() {
    let samples = [proto::to_l16(0.25), proto::to_l16(-0.5)].repeat(240);
    for (channels, frame) in [
        (1, vec![-0.125]),
        (2, vec![0.25, -0.5]),
        (4, vec![0.25, -0.5, 0.0, 0.0]),
    ] {
        let (mut p, _, _, data) = playout(channels);
        p.push(packet(1, 0, Payload::PcmStereo(samples.clone())));
        p.tick(&|t| Some(t));
        let data = data.lock().unwrap();
        assert_eq!(data.len(), 240 * channels);
        assert!(near(&data[..channels], &frame), "{:?}", &data[..channels]);
        assert!(near(&data[239 * channels..], &frame));
        assert_eq!(p.stats().channels, Some(2));
    }
}

#[test]
fn test_a_lost_stereo_opus_packet_is_concealed() {
    let mut enc = opus_pure::OpusEncoder::new(48_000, 2, opus_pure::Application::Audio).unwrap();
    let mut coded = Vec::new();
    for n in 0..10usize {
        let pcm: Vec<f32> = (n * 960..(n + 1) * 960)
            .flat_map(|i| [0.4 * (i as f32 * 0.05).sin(), 0.0])
            .collect();
        let mut out = vec![0u8; 1200];
        let len = enc.encode(&pcm, 960, &mut out).unwrap();
        coded.push(out[..len].to_vec());
    }
    let (mut p, clock, _, data) = playout(2);
    for (n, c) in coded.into_iter().enumerate() {
        if n != 5 {
            p.push(packet(1, n as u32 * 960, Payload::OpusStereo(c)));
        }
    }
    p.tick(&|t| Some(t));
    clock.set(100 * MS + 4 * 20 * MS + 5 * MS);
    p.tick(&|t| Some(t));
    let data = data.lock().unwrap();
    assert_eq!(data.len(), 10 * 960 * 2, "nothing is missing");
    let gap = &data[5 * 960 * 2..6 * 960 * 2];
    let peak = |c: usize| {
        let side = gap.iter().skip(c).step_by(2);
        side.fold(0.0f32, |m, x| m.max(x.abs()))
    };
    assert!(peak(0) > 0.1 && peak(1) < 0.05, "{} {}", peak(0), peak(1));
    assert_eq!(p.stats().lost_frames, 960);
}

/// The daemon opens a new stream when it starts to send something else; its
/// epoch may be the same number.
#[test]
fn test_a_new_stream_starts_over() {
    let (mut p, _, shared, data) = playout(2);
    p.push(packet(1, 0, Payload::Pcm(vec![proto::to_l16(0.5); 480])));
    p.tick(&|t| Some(t));
    assert_eq!(data.lock().unwrap().len(), 480 * 2);
    // Far off in timestamp, as streams start anywhere.
    let mut other = packet(
        2,
        3_000_000_000,
        Payload::PcmStereo([proto::to_l16(0.25), proto::to_l16(-0.5)].repeat(240)),
    );
    other.pts_ns = 100 * MS;
    p.push(other);
    assert!(
        shared.flush.load(Ordering::Acquire),
        "the old one is dropped"
    );
    shared.flush.store(false, Ordering::Release);
    data.lock().unwrap().clear();
    p.tick(&|t| Some(t));
    assert!(near(&data.lock().unwrap()[..2], &[0.25, -0.5]));
    assert_eq!(p.stats().late_packets, 0);
}
