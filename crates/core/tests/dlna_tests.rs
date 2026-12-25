// SPDX-License-Identifier: Apache-2.0

//! DLNA renderers against a mock renderer (SOAP fixtures): SSDP discovery,
//! descriptions (Sonos-shaped and plain), SetAVTransportURI with DIDL-Lite
//! and a token bound to the renderer, Play, Stop after the sink closes,
//! volume, a refused first URI, settings, and a restart when the renderer
//! never fetches the stream. Simulation only: no real renderer is involved.

mod support;

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use audio_ninja::clock::MonotonicClock;
use audio_ninja::sink::dlna::http::Url;
use audio_ninja::sink::dlna::{
    self, parse_description, xml, DlnaServer, PlayState, RememberedRenderer, RendererSettings,
};
use audio_ninja::sink::http_stream::{StreamFormat, StreamHub};
use audio_ninja::sink::{SinkKind, SpeakerSink};
use support::mock_renderer::{MockRenderer, Options, UDN};

const WAIT: Duration = Duration::from_secs(10);

fn server(mock: &MockRenderer) -> (Arc<DlnaServer>, Arc<StreamHub>) {
    let hub = StreamHub::new(Arc::new(MonotonicClock::new()));
    hub.set_port(18080);
    let server = DlnaServer::new(hub.clone(), mock.ssdp);
    server.set_timing(Duration::from_millis(200), Duration::from_millis(1500));
    (server, hub)
}

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn test_parses_a_sonos_description() {
    let root = xml::parse(include_str!("fixtures/dlna/sonos-description.xml")).unwrap();
    let loc = Url::parse("http://192.168.1.20:1400/xml/device_description.xml").unwrap();
    let d = parse_description(&root, &loc).unwrap();
    assert_eq!(d.udn, UDN);
    assert_eq!(d.name, "Kitchen");
    assert_eq!(d.manufacturer, "Sonos, Inc.");
    assert_eq!(d.model, "Sonos One");
    assert_eq!(
        d.av_transport.control.to_string(),
        "http://192.168.1.20:1400/MediaRenderer/AVTransport/Control"
    );
    assert_eq!(
        d.av_transport.service_type,
        "urn:schemas-upnp-org:service:AVTransport:1"
    );
    // The renderer's own ConnectionManager, not the media server's.
    assert_eq!(
        d.connection_manager.unwrap().control.path,
        "/MediaRenderer/ConnectionManager/Control"
    );
    assert!(d.rendering_control.is_some());
}

#[test]
fn test_parses_a_plain_description_with_url_base() {
    let root = xml::parse(include_str!("fixtures/dlna/simple-description.xml")).unwrap();
    let loc = Url::parse("http://10.0.0.9:49152/description.xml").unwrap();
    let d = parse_description(&root, &loc).unwrap();
    assert_eq!(d.udn, "5f9ec1b3-ed59-79bb-4530-745bdbe1f4a0");
    assert_eq!(d.name, "Living room & den");
    assert_eq!(
        d.av_transport.service_type,
        "urn:schemas-upnp-org:service:AVTransport:2"
    );
    assert_eq!(
        d.av_transport.control.to_string(),
        "http://10.0.0.9:49152/upnp/control/AVTransport"
    );
    assert!(d.rendering_control.is_none());
    assert!(d.connection_manager.is_none());
    let no_av =
        include_str!("fixtures/dlna/simple-description.xml").replace("AVTransport:2", "Other:1");
    assert!(parse_description(&xml::parse(&no_av).unwrap(), &loc).is_err());
}

#[test]
fn test_discovers_plays_and_stops_a_renderer() {
    let mock = MockRenderer::start(Options::default());
    let (server, hub) = server(&mock);
    assert_eq!(server.search().unwrap(), 1);

    let infos = server.renderers();
    assert_eq!(infos.len(), 1);
    let info = &infos[0];
    assert_eq!(info.id, format!("dlna:{UDN}"));
    assert_eq!(info.kind, SinkKind::Dlna);
    assert!(info.capabilities.stereo_zone);
    assert_eq!(info.channels, 2);
    assert!(
        info.name.contains("Kitchen") && info.name.contains("stereo zone"),
        "{}",
        info.name
    );

    let st = server.status(UDN).unwrap();
    assert!(st.online);
    assert_eq!(st.state, PlayState::Idle);
    assert_eq!(st.buffer_ms, dlna::DEFAULT_BUFFER_MS);
    assert_eq!(st.latency_ms, dlna::DEFAULT_BUFFER_MS - 200);
    assert_eq!(
        st.supported_formats,
        [StreamFormat::Flac, StreamFormat::Wav, StreamFormat::L16]
    );
    assert!(st.has_volume);
    assert_eq!(st.address, Some("127.0.0.1".parse().unwrap()));

    let mut sink = server.open(UDN, 48_000).unwrap();
    assert_eq!(sink.id(), format!("dlna:{UDN}"));
    assert_eq!(sink.channels(), 2);
    assert_eq!(sink.lead_ns(), 200_000_000);
    assert_eq!(
        sink.shared()
            .device_latency_ns
            .load(std::sync::atomic::Ordering::Relaxed),
        1_800_000_000
    );
    assert_eq!(sink.write_interleaved(&[0.0; 960]), 480);

    let set = mock
        .wait_for("SetAVTransportURI", 1, WAIT)
        .expect("SetAVTransportURI");
    mock.wait_for("Play", 1, WAIT).expect("Play");
    assert_eq!(set.arg("InstanceID").as_deref(), Some("0"));
    let uri = set.arg("CurrentURI").unwrap();
    let prefix = format!("http://127.0.0.1:18080/stream/dlna:{UDN}.flac?t=");
    assert!(uri.starts_with(&prefix), "{uri}");
    let token = &uri[prefix.len()..];
    let stream = hub.get(&format!("dlna:{UDN}")).expect("stream registered");
    let local: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(stream.check_token(token, local));
    assert!(!stream.check_token(token, "10.1.2.3".parse().unwrap()));
    // The metadata names the same URL and format.
    let meta = xml::parse(&set.arg("CurrentURIMetaData").unwrap()).unwrap();
    let res = meta.find("res").unwrap();
    assert_eq!(res.text(), uri);
    assert_eq!(res.attr("protocolInfo"), Some("http-get:*:audio/flac:*"));
    wait_until("playing", || {
        server.status(UDN).unwrap().state == PlayState::Playing
    });
    assert_eq!(
        server.status(UDN).unwrap().playing_format,
        Some(StreamFormat::Flac)
    );
    assert!(server.status(UDN).unwrap().in_use);

    // Closing and reopening at once (the engine reconfiguring) does not
    // interrupt the renderer.
    drop(sink);
    let sink = server.open(UDN, 48_000).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(mock.count("Stop"), 0);
    assert_eq!(mock.count("Play"), 1);

    drop(sink);
    mock.wait_for("Stop", 1, WAIT)
        .expect("Stop after the sink closes");
    wait_until("idle", || {
        server.status(UDN).unwrap().state == PlayState::Idle
    });
    assert!(!stream.check_token(token, local), "tokens are withdrawn");
}

#[test]
fn test_volume() {
    let mock = MockRenderer::start(Options::default());
    let (server, _hub) = server(&mock);
    server.search().unwrap();
    assert_eq!(server.volume(UDN).unwrap(), 25);
    server.set_volume(UDN, 60).unwrap();
    assert_eq!(mock.volume(), 60);
    assert_eq!(server.volume(UDN).unwrap(), 60);
    assert!(server.set_volume(UDN, 101).is_err());
    let set = mock.wait_for("SetVolume", 1, WAIT).unwrap();
    assert_eq!(set.arg("Channel").as_deref(), Some("Master"));
    assert!(server.volume("nobody").is_err());
}

#[test]
fn test_retries_a_refused_uri_after_stop() {
    let mock = MockRenderer::start(Options {
        fail_first_set: true,
        ..Default::default()
    });
    let (server, _hub) = server(&mock);
    server.search().unwrap();
    let _sink = server.open(UDN, 44_100).unwrap();
    mock.wait_for("Play", 1, WAIT)
        .expect("Play after the retry");
    assert_eq!(
        mock.actions()
            .iter()
            .filter(|a| *a != "GetProtocolInfo")
            .cloned()
            .collect::<Vec<_>>()[..4],
        ["SetAVTransportURI", "Stop", "SetAVTransportURI", "Play"]
    );
}

#[test]
fn test_restarts_a_renderer_that_does_not_fetch() {
    // The mock never fetches the stream, so after the reconnect time the
    // controller points it at the stream again.
    let mock = MockRenderer::start(Options::default());
    let (server, _hub) = server(&mock);
    server.search().unwrap();
    let _sink = server.open(UDN, 48_000).unwrap();
    mock.wait_for("Play", 1, WAIT).unwrap();
    mock.wait_for("Play", 2, WAIT).expect("started again");
    assert!(mock.count("SetAVTransportURI") >= 2);
}

#[test]
fn test_settings_and_remembered_renderers() {
    let mock = MockRenderer::start(Options::default());
    let (server, hub) = server(&mock);
    // Known from the setup before any search.
    let remembered = RememberedRenderer {
        udn: UDN.into(),
        name: "Kitchen".into(),
        location: format!("http://{}/xml/device_description.xml", mock.http),
        settings: RendererSettings {
            buffer_ms: 3000,
            format: Some(StreamFormat::Wav),
        },
    };
    server.remember(&remembered).unwrap();
    assert!(server
        .remember(&RememberedRenderer {
            udn: "a/b".into(),
            ..remembered.clone()
        })
        .is_err());
    let st = server.status(UDN).unwrap();
    assert!(!st.online);
    assert_eq!((st.buffer_ms, st.latency_ms), (3000, 2800));
    assert!(server.renderers()[0].name.contains("not seen"));
    assert_eq!(server.remembered(UDN).unwrap(), remembered);

    // It still plays: the description is fetched from the saved location.
    let sink = server.open(UDN, 48_000).unwrap();
    let set = mock.wait_for("SetAVTransportURI", 1, WAIT).unwrap();
    assert!(
        set.arg("CurrentURI").unwrap().contains(".wav?t="),
        "the chosen format"
    );
    assert_eq!(hub.get(&format!("dlna:{UDN}")).unwrap().buffer_ms(), 3000);

    // A new format restarts it.
    server
        .set_settings(
            UDN,
            RendererSettings {
                buffer_ms: 1000,
                format: Some(StreamFormat::L16),
            },
        )
        .unwrap();
    let set = mock.wait_for("SetAVTransportURI", 2, WAIT).unwrap();
    assert!(set.arg("CurrentURI").unwrap().contains(".l16?t="));
    let meta = set.arg("CurrentURIMetaData").unwrap();
    assert!(meta.contains("audio/L16;rate=48000;channels=2"), "{meta}");
    assert_eq!(hub.get(&format!("dlna:{UDN}")).unwrap().buffer_ms(), 1000);
    assert!(server
        .set_settings(
            UDN,
            RendererSettings {
                buffer_ms: 40_000,
                format: None
            }
        )
        .is_err());
    drop(sink);

    // Search finds it again and marks it online.
    server.search().unwrap();
    assert!(server.status(UDN).unwrap().online);
    assert_eq!(server.statuses().len(), 1);
}

#[test]
fn test_a_renderer_elsewhere_needs_network_access() {
    // A renderer that is not on this machine cannot reach a daemon that
    // listens on loopback only: the sink opens, and the error says why.
    let hub = StreamHub::new(Arc::new(MonotonicClock::new()));
    let server = DlnaServer::new(hub, "127.0.0.1:9".parse().unwrap());
    server
        .remember(&RememberedRenderer {
            udn: "far".into(),
            name: "Far".into(),
            location: "http://192.0.2.1:1400/d.xml".into(),
            settings: RendererSettings::default(),
        })
        .unwrap();
    let _sink = server.open("far", 48_000).unwrap();
    wait_until("an error", || {
        server.status("far").unwrap().state == PlayState::Error
    });
    assert_eq!(
        server.status("far").unwrap().last_error.as_deref(),
        Some(dlna::UNREACHABLE)
    );
    assert!(!server.network_reachable());
}
