// SPDX-License-Identifier: Apache-2.0

//! Google Cast devices against a mock device speaking CASTV2 over TLS:
//! launching the media receiver, loading the stream with a token bound to the
//! device, stopping after the sink closes, volume, a refused load, dropped
//! connections, a device that never fetches, a device someone else takes over,
//! groups, and settings. Simulation only: no real device is involved.

mod support;

use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use audio_ninja::clock::MonotonicClock;
use audio_ninja::sink::cast::{
    self, CastServer, DeviceSettings, DeviceStatus, Found, PlayState, RememberedDevice,
};
use audio_ninja::sink::http_stream::{StreamFormat, StreamHub};
use audio_ninja::sink::{SinkError, SinkKind, SpeakerSink};
use serde_json::Value;
use support::mock_cast::{MockCast, Options, ID};

const WAIT: Duration = Duration::from_secs(10);
/// Long enough for the controller to do something it should not.
const SETTLE: Duration = Duration::from_millis(600);

fn found(mock: &MockCast) -> Found {
    Found {
        id: ID.into(),
        name: "Kitchen".into(),
        model: "Nest Mini".into(),
        address: mock.addr,
        group: false,
    }
}

/// A server that knows the mock, and does not mind that it never fetches.
fn server(mock: &MockCast) -> (Arc<CastServer>, Arc<StreamHub>) {
    let hub = StreamHub::new(Arc::new(MonotonicClock::new()));
    hub.set_port(18080);
    let server = CastServer::new(hub.clone());
    server.set_timing(Duration::from_millis(200), Duration::from_secs(60));
    server.found(found(mock));
    (server, hub)
}

fn status(server: &CastServer) -> DeviceStatus {
    server.status(ID).unwrap()
}

fn wait_for_state(server: &CastServer, state: PlayState) {
    let deadline = Instant::now() + WAIT;
    while status(server).state != state {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {state:?}: {:?}",
            status(server)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn url(load: &Value) -> String {
    load["media"]["contentId"].as_str().unwrap().to_string()
}

#[test]
fn test_plays_and_stops_a_device() {
    let mock = MockCast::start(Options::default());
    let (server, hub) = server(&mock);

    let info = server.probe(ID).unwrap();
    assert_eq!(info.id, format!("cast:{ID}"));
    assert_eq!(info.kind, SinkKind::Cast);
    assert_eq!(info.name, "Kitchen (Google Cast, stereo zone)");
    assert!(info.capabilities.stereo_zone && !info.capabilities.discrete_channels);
    assert_eq!(info.channels, 2);
    assert_eq!(server.devices(), [info]);
    let st = status(&server);
    assert!(st.online && !st.in_use && !st.group);
    assert_eq!(st.state, PlayState::Idle);
    assert_eq!(st.buffer_ms, cast::DEFAULT_BUFFER_MS);
    assert_eq!(st.latency_ms, cast::DEFAULT_BUFFER_MS - 200);
    assert_eq!(mock.connections(), 0, "nothing is sent until it is used");

    let mut sink = server.open(ID, 48_000).unwrap();
    assert_eq!(sink.id(), format!("cast:{ID}"));
    assert_eq!(sink.channels(), 2);
    assert_eq!(sink.lead_ns(), 200_000_000);
    assert_eq!(
        sink.shared().device_latency_ns.load(Ordering::Relaxed),
        2_800_000_000
    );
    assert_eq!(sink.write_interleaved(&[0.0; 960]), 480);

    // The media receiver is launched and given the stream.
    let load = mock.wait_for("LOAD", 1, WAIT).expect("LOAD");
    assert_eq!(mock.app().as_deref(), Some("CC1AD845"));
    assert_eq!(load["sessionId"], "session-1");
    assert_eq!(load["autoplay"], true);
    assert_eq!(load["media"]["streamType"], "LIVE");
    assert_eq!(load["media"]["contentType"], "audio/wav");
    assert_eq!(load["media"]["metadata"]["title"], "Audio Ninja");
    let url = url(&load);
    let prefix = format!("http://127.0.0.1:18080/stream/cast:{ID}.wav?t=");
    assert!(url.starts_with(&prefix), "{url}");
    let token = &url[prefix.len()..];
    let stream = hub.get(&format!("cast:{ID}")).expect("stream registered");
    let local: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(stream.check_token(token, local));
    assert!(!stream.check_token(token, "10.1.2.3".parse().unwrap()));
    wait_for_state(&server, PlayState::Playing);
    assert_eq!(status(&server).playing_format, Some(StreamFormat::Wav));
    assert!(status(&server).in_use);
    mock.wait_for("PONG", 1, WAIT).expect("heartbeats answered");

    // Closing and reopening at once (the engine reconfiguring) does not
    // interrupt the device.
    drop(sink);
    let sink = server.open(ID, 48_000).unwrap();
    std::thread::sleep(SETTLE);
    assert_eq!((mock.count("STOP"), mock.count("LOAD")), (0, 1));

    drop(sink);
    let stop = mock.wait_for("STOP", 1, WAIT).expect("STOP");
    assert_eq!(stop["sessionId"], "session-1");
    wait_for_state(&server, PlayState::Idle);
    assert_eq!(mock.app(), None);
    assert!(!stream.check_token(token, local), "tokens are withdrawn");

    // And it can be used again.
    let _sink = server.open(ID, 48_000).unwrap();
    mock.wait_for("LOAD", 2, WAIT).expect("LOAD again");
    wait_for_state(&server, PlayState::Playing);
}

#[test]
fn test_volume() {
    let mock = MockCast::start(Options::default());
    let (server, _hub) = server(&mock);
    assert_eq!(server.volume(ID).unwrap(), 25);
    server.set_volume(ID, 60).unwrap();
    assert_eq!(mock.volume(), 0.6);
    assert_eq!(server.volume(ID).unwrap(), 60);
    assert!(server.set_volume(ID, 101).is_err());
    assert!(server.volume("nobody").is_err());

    let fixed = MockCast::start(Options {
        fixed_volume: true,
        ..Default::default()
    });
    server.found(found(&fixed));
    let err = server.set_volume(ID, 10).unwrap_err();
    assert!(err.contains("fixed volume"), "{err}");
}

#[test]
fn test_tries_again_after_a_refused_load() {
    let mock = MockCast::start(Options {
        fail_first_load: true,
        ..Default::default()
    });
    let (server, _hub) = server(&mock);
    let _sink = server.open(ID, 44_100).unwrap();
    wait_for_state(&server, PlayState::Error);
    let why = status(&server).last_error.unwrap();
    assert!(why.contains("LOAD_FAILED"), "{why}");
    mock.wait_for("LOAD", 2, WAIT).expect("a second try");
    wait_for_state(&server, PlayState::Playing);
    assert_eq!(status(&server).last_error, None);
}

#[test]
fn test_reconnects_when_the_connection_drops() {
    let mock = MockCast::start(Options::default());
    let (server, _hub) = server(&mock);
    let _sink = server.open(ID, 48_000).unwrap();
    wait_for_state(&server, PlayState::Playing);
    mock.drop_connections();
    // Its own app still runs there, which does not count as someone else's.
    mock.wait_for("LOAD", 2, WAIT).expect("loaded again");
    wait_for_state(&server, PlayState::Playing);
    assert_eq!(mock.connections(), 2);
}

#[test]
fn test_loads_again_when_the_stream_is_not_fetched() {
    let mock = MockCast::start(Options::default());
    let (server, _hub) = server(&mock);
    server.set_timing(Duration::from_millis(200), Duration::from_millis(500));
    let _sink = server.open(ID, 48_000).unwrap();
    mock.wait_for("LOAD", 3, WAIT).expect("loaded again");
    assert_eq!(mock.connections(), 1, "over the same connection");

    // Someone pausing it is no reason to.
    mock.player("PAUSED", None);
    wait_for_state(&server, PlayState::Paused);
    let loads = mock.count("LOAD");
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(mock.count("LOAD"), loads);
    mock.player("PLAYING", None);
    mock.wait_for("LOAD", loads + 1, WAIT).expect("again");
}

#[test]
fn test_loads_again_when_the_player_fails() {
    let mock = MockCast::start(Options::default());
    let (server, _hub) = server(&mock);
    let _sink = server.open(ID, 48_000).unwrap();
    wait_for_state(&server, PlayState::Playing);
    mock.player("IDLE", Some("ERROR"));
    wait_for_state(&server, PlayState::Error);
    mock.wait_for("LOAD", 2, WAIT).expect("loaded again");
    wait_for_state(&server, PlayState::Playing);
}

#[test]
fn test_leaves_a_device_someone_else_took() {
    let mock = MockCast::start(Options::default());
    let (server, _hub) = server(&mock);
    assert!(server.resume(ID).is_err(), "not in use");
    let sink = server.open(ID, 48_000).unwrap();
    wait_for_state(&server, PlayState::Playing);

    // Another app: hands off, also when the engine reopens its outputs.
    mock.take_over(Some("Spotify"));
    wait_for_state(&server, PlayState::TakenOver);
    assert_eq!(
        status(&server).last_error.as_deref(),
        Some(cast::TAKEN_OVER)
    );
    drop(sink);
    let sink = server.open(ID, 48_000).unwrap();
    std::thread::sleep(SETTLE);
    assert_eq!(mock.count("LOAD"), 1);
    assert_eq!(mock.app().as_deref(), Some("Spotify"));

    // Until the user asks for it.
    server.retake(ID);
    mock.wait_for("LOAD", 2, WAIT).expect("taken back");
    wait_for_state(&server, PlayState::Playing);
    assert_eq!(status(&server).last_error, None);
    server.retake(ID); // it plays already
    std::thread::sleep(SETTLE);
    assert_eq!(mock.count("LOAD"), 2);

    // Stopped from the phone: it stays stopped.
    mock.take_over(None);
    wait_for_state(&server, PlayState::TakenOver);
    server.retake("nobody");
    std::thread::sleep(SETTLE);
    assert_eq!(mock.count("LOAD"), 2);

    // Taken out of the zones, someone else's app is not stopped.
    mock.take_over(Some("Spotify"));
    drop(sink);
    wait_for_state(&server, PlayState::Idle);
    assert_eq!(mock.count("STOP"), 0);
    assert_eq!(mock.app().as_deref(), Some("Spotify"));

    // Put back in, it plays: that is the user asking.
    let _sink = server.open(ID, 48_000).unwrap();
    wait_for_state(&server, PlayState::Playing);
    assert_eq!(mock.app().as_deref(), Some("CC1AD845"));
}

#[test]
fn test_does_not_take_over_when_reconnecting() {
    let mock = MockCast::start(Options::default());
    let (server, _hub) = server(&mock);
    let _sink = server.open(ID, 48_000).unwrap();
    wait_for_state(&server, PlayState::Playing);
    // The connection drops, and by the time it is back something else plays.
    mock.drop_connections();
    wait_for_state(&server, PlayState::Error);
    mock.take_over(Some("Spotify"));
    wait_for_state(&server, PlayState::TakenOver);
    assert_eq!(mock.count("LOAD"), 1);
    assert_eq!(mock.app().as_deref(), Some("Spotify"));
}

#[test]
fn test_settings_and_remembered_devices() {
    let mock = MockCast::start(Options::default());
    let hub = StreamHub::new(Arc::new(MonotonicClock::new()));
    let server = CastServer::new(hub.clone());
    server.set_timing(Duration::from_millis(200), Duration::from_secs(60));
    // Known from the setup before it announces itself.
    let remembered = RememberedDevice {
        id: ID.into(),
        name: "Kitchen".into(),
        address: mock.addr,
        group: false,
        settings: DeviceSettings {
            buffer_ms: 4000,
            format: Some(StreamFormat::Flac),
        },
    };
    server.remember(&remembered).unwrap();
    let bad = RememberedDevice {
        id: "a/b".into(),
        ..remembered.clone()
    };
    assert!(server.remember(&bad).is_err());
    let st = status(&server);
    assert!(!st.online);
    assert_eq!((st.buffer_ms, st.latency_ms), (4000, 3800));
    assert!(server.devices()[0].name.ends_with("not seen)"));
    assert_eq!(server.remembered(ID).unwrap(), remembered);

    // It still plays, in the chosen format.
    let _sink = server.open(ID, 48_000).unwrap();
    let load = mock.wait_for("LOAD", 1, WAIT).unwrap();
    assert!(url(&load).contains(".flac?t="));
    assert_eq!(load["media"]["contentType"], "audio/flac");
    assert_eq!(hub.get(&format!("cast:{ID}")).unwrap().buffer_ms(), 4000);

    // A new format loads the stream again, on the same connection.
    let settings = |buffer_ms, format| DeviceSettings { buffer_ms, format };
    server.set_settings(ID, settings(1000, None)).unwrap();
    let load = mock.wait_for("LOAD", 2, WAIT).unwrap();
    assert!(url(&load).contains(".wav?t="));
    assert_eq!(hub.get(&format!("cast:{ID}")).unwrap().buffer_ms(), 1000);
    std::thread::sleep(SETTLE);
    assert_eq!(status(&server).state, PlayState::Playing);
    assert_eq!(mock.connections(), 1);
    let l16 = settings(1000, Some(StreamFormat::L16));
    assert!(server.set_settings(ID, l16).is_err());
    assert!(server.set_settings(ID, settings(40_000, None)).is_err());

    // Announced, it is online and keeps its settings; withdrawn, it is not.
    server.found(found(&mock));
    assert!(status(&server).online);
    assert_eq!(status(&server).buffer_ms, 1000);
    assert_eq!(server.statuses().len(), 1);
    server.lost(ID);
    assert!(!status(&server).online);
}

#[test]
fn test_a_group_moves_to_another_speaker() {
    let first = MockCast::start(Options::default());
    let second = MockCast::start(Options::default());
    let (server, hub) = server(&first);
    let group = |mock: &MockCast| Found {
        name: "Downstairs".into(),
        model: "Google Cast Group".into(),
        group: true,
        ..found(mock)
    };
    server.found(group(&first));
    assert!(status(&server).group);
    let _sink = server.open(ID, 48_000).unwrap();
    let load = first.wait_for("LOAD", 1, WAIT).unwrap();
    // Any speaker of the group may fetch the stream.
    let url = url(&load);
    let token = url.split_once("?t=").unwrap().1;
    let stream = hub.get(&format!("cast:{ID}")).unwrap();
    assert!(stream.check_token(token, "10.1.2.3".parse().unwrap()));

    // Another speaker answers for the group now.
    server.found(group(&second));
    first.drop_connections();
    second.wait_for("LOAD", 1, WAIT).expect("followed");
}

#[test]
fn test_a_device_elsewhere_needs_network_access() {
    // A device that is not on this machine cannot reach a daemon that listens
    // on loopback only: the sink opens, and the error says why.
    let mock = MockCast::start(Options::default());
    let (server, _hub) = server(&mock);
    server.found(Found {
        id: "far".into(),
        address: "192.0.2.1:8009".parse().unwrap(),
        ..found(&mock)
    });
    let _sink = server.open("far", 48_000).unwrap();
    let deadline = Instant::now() + WAIT;
    while server.status("far").unwrap().state != PlayState::Error {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let st = server.status("far").unwrap();
    assert_eq!(st.last_error.as_deref(), Some(cast::UNREACHABLE));
    // Nor does it play at every rate.
    let err = server.open(ID, 192_000).err().unwrap();
    assert!(matches!(err, SinkError::Open { .. }), "{err}");
}
