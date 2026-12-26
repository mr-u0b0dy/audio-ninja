// SPDX-License-Identifier: Apache-2.0

//! The DLNA receiver driven the way a music app does it: found by an SSDP
//! search, described, and controlled with SOAP over a real HTTP connection.
//! It plays from a local test server. Loopback only: no real app or phone.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::response::{IntoResponse, Redirect};
use axum::routing::{any, get, post};
use axum::Router;
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::sink::dlna::http::{self, HttpError, Url};
use audio_ninja::sink::dlna::xml::{self, Element};
use audio_ninja::sink::dlna::{ssdp, DlnaServer};
use audio_ninja::sink::http_stream::StreamHub;
use audio_ninja_daemon::audio_engine::{AudioEngineHandle, PlayState};
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::receivers::{self, dlna::DlnaReceiver, ReceiverHub};
use audio_ninja_daemon::{api, AppState, OutputKind};

const AVT: &str = "urn:schemas-upnp-org:service:AVTransport:1";
const RC: &str = "urn:schemas-upnp-org:service:RenderingControl:1";

/// Stereo 16-bit WAV: a 440 Hz tone.
fn tone_wav(seconds: f32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::new(&mut bytes, spec).unwrap();
    for i in 0..(48_000.0 * seconds) as usize {
        let s =
            (0.3 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 32767.0) as i16;
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    bytes.into_inner()
}

/// The phone's side: serves tracks, and takes events.
struct Phone {
    base: String,
    events: Arc<Mutex<Vec<String>>>,
    fetches: Arc<AtomicUsize>,
}

async fn phone() -> Phone {
    let events: Arc<Mutex<Vec<String>>> = Default::default();
    let fetches: Arc<AtomicUsize> = Default::default();
    let wav = |seconds: f32, chunked: bool, fetches: Arc<AtomicUsize>| {
        let bytes = tone_wav(seconds);
        get(move || async move {
            fetches.fetch_add(1, Ordering::SeqCst);
            let body = if chunked {
                // No length, as when a phone transcodes on the fly.
                Body::from_stream(futures_util::stream::iter(
                    bytes
                        .chunks(8192)
                        .map(|c| Ok::<_, std::io::Error>(c.to_vec()))
                        .collect::<Vec<_>>(),
                ))
            } else {
                Body::from(bytes)
            };
            ([("content-type", "audio/wav")], body)
        })
    };
    let app = Router::new()
        .route("/long.wav", wav(30.0, false, fetches.clone()))
        .route("/other.wav", wav(30.0, false, fetches.clone()))
        .route("/short.wav", wav(0.6, true, fetches.clone()))
        .route("/away", get(|| async { Redirect::to("/long.wav") }))
        .route(
            "/cover",
            get(|| async { &include_bytes!("../../core/tests/fixtures/cover.png")[..] }),
        )
        .route(
            "/events",
            any(
                |State(log): State<Arc<Mutex<Vec<String>>>>, req: Request<Body>| async move {
                    let seq = req.headers()["seq"].to_str().unwrap().to_string();
                    let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                        .await
                        .unwrap();
                    let doc = xml::parse(std::str::from_utf8(&body).unwrap()).unwrap();
                    let change = doc.find("LastChange").unwrap().text();
                    log.lock().unwrap().push(format!("{seq} {change}"));
                    StatusCode::OK.into_response()
                },
            ),
        )
        .with_state(events.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Phone {
        base,
        events,
        fetches,
    }
}

struct Rig {
    app: Router,
    state: AppState,
    receiver: Arc<DlnaReceiver>,
    audio: AudioEngineHandle,
    dir: tempfile::TempDir,
}

async fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    rig_in(dir).await
}

async fn rig_in(dir: tempfile::TempDir) -> Rig {
    let store = ConfigStore::new(dir.path().join("daemon.toml"));
    let receiver = Arc::new(DlnaReceiver::searched_on(SocketAddrV4::new(
        Ipv4Addr::LOCALHOST,
        0,
    )));
    let mut state = AppState::with_config(OutputKind::Null, store);
    state.receivers = Arc::new(ReceiverHub::with(vec![receiver.clone()]));
    let app = Router::new()
        .route(
            "/api/v1/receivers",
            get(receivers::list).post(receivers::set_policy),
        )
        .route(
            "/api/v1/receivers/{id}",
            get(receivers::get_one).post(receivers::update),
        )
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .with_state(state.clone());
    let audio = state.engine.read().await.audio();
    Rig {
        app,
        state,
        receiver,
        audio,
        dir,
    }
}

/// A port nobody has right now.
fn free_port() -> u16 {
    std::net::TcpListener::bind("0.0.0.0:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

impl Rig {
    async fn api(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if body.is_some() {
            req = req.header("content-type", "application/json");
        }
        let body = body.map_or(Body::empty(), |v| Body::from(v.to_string()));
        let resp = self
            .app
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// Turn the receiver on, on a port of its own for this test.
    async fn enable(&self) -> Controller {
        for _ in 0..5 {
            let port = free_port();
            let (code, _) = self
                .api(
                    "POST",
                    "/api/v1/receivers/dlna",
                    Some(json!({ "enabled": true, "port": port, "name": "Den" })),
                )
                .await;
            if code == StatusCode::OK {
                return Controller { port };
            }
        }
        panic!("no free port");
    }

    async fn play_a_file_here(&self) {
        let path = self.dir.path().join("local.wav");
        std::fs::write(&path, tone_wav(30.0)).unwrap();
        let (code, _) = self
            .api(
                "POST",
                "/api/v1/transport/load-file",
                Some(json!({ "file_path": path })),
            )
            .await;
        assert_eq!(code, StatusCode::OK);
        let (code, _) = self.api("POST", "/api/v1/transport/play", None).await;
        assert_eq!(code, StatusCode::OK);
    }

    /// The engine follows a pause or stop a moment later.
    async fn wait_until_quiet(&self) {
        let until = Instant::now() + Duration::from_secs(5);
        while self.audio.snapshot().state == PlayState::Playing {
            assert!(Instant::now() < until, "still playing");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn stream_url(&self) -> Option<String> {
        self.audio.snapshot().stream.map(|s| s.url)
    }
}

/// A control point: what an app on the phone does.
#[derive(Clone, Copy)]
struct Controller {
    port: u16,
}

impl Controller {
    async fn call(
        &self,
        service: &'static str,
        action: &'static str,
        args: &[(&'static str, &str)],
    ) -> Result<Element, u32> {
        let name = service.split(':').nth(3).unwrap();
        let url = Url::parse(&format!(
            "http://127.0.0.1:{}/dlna/{name}/control",
            self.port
        ))
        .unwrap();
        let mut all = vec![("InstanceID", "0".to_string())];
        all.extend(args.iter().map(|(k, v)| (*k, v.to_string())));
        tokio::task::spawn_blocking(move || {
            let args: Vec<(&str, &str)> = all.iter().map(|(k, v)| (*k, v.as_str())).collect();
            http::soap_call(&url, service, action, &args)
        })
        .await
        .unwrap()
        .map_err(|e| match e {
            HttpError::Upnp { code, .. } => code,
            e => panic!("{action}: {e}"),
        })
    }

    async fn set(&self, url: &str, metadata: &str) -> Result<Element, u32> {
        self.call(
            AVT,
            "SetAVTransportURI",
            &[("CurrentURI", url), ("CurrentURIMetaData", metadata)],
        )
        .await
    }

    async fn play(&self) -> Result<Element, u32> {
        self.call(AVT, "Play", &[("Speed", "1")]).await
    }

    async fn state(&self) -> String {
        self.call(AVT, "GetTransportInfo", &[])
            .await
            .unwrap()
            .child_text("CurrentTransportState")
            .unwrap()
    }

    async fn wait_for(&self, want: &str) {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let s = self.state().await;
            if s == want {
                return;
            }
            assert!(Instant::now() < until, "{s}, not {want}");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    async fn position(&self) -> String {
        self.call(AVT, "GetPositionInfo", &[])
            .await
            .unwrap()
            .child_text("RelTime")
            .unwrap()
    }

    async fn volume(&self) -> String {
        self.call(RC, "GetVolume", &[("Channel", "Master")])
            .await
            .unwrap()
            .child_text("CurrentVolume")
            .unwrap()
    }
}

fn didl(title: &str, duration: &str) -> String {
    format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\"><item id=\"1\" parentID=\"0\" restricted=\"1\"><dc:title>{title}</dc:title><upnp:artist>The Band</upnp:artist><upnp:class>object.item.audioItem.musicTrack</upnp:class><res duration=\"{duration}\" protocolInfo=\"http-get:*:audio/wav:*\">x</res></item></DIDL-Lite>"
    )
}

/// One raw HTTP request; the whole answer.
async fn raw(port: u16, request: String) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    s.write_all(request.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut out))
        .await
        .unwrap()
        .unwrap();
    String::from_utf8_lossy(&out).into_owned()
}

/// The card's "done when": found, described, driven with SOAP, and playback
/// starts. Then pause, seek, volume, stop.
#[tokio::test(flavor = "multi_thread")]
async fn test_an_app_finds_it_and_plays_to_it() {
    let rig = rig().await;
    let phone = phone().await;

    // Off until turned on.
    let (_, v) = rig.api("GET", "/api/v1/receivers", None).await;
    assert_eq!(v["policy"], "last_wins");
    assert_eq!(v["receivers"][0]["id"], "dlna");
    assert_eq!(v["receivers"][0]["enabled"], false);
    assert_eq!(v["receivers"][0]["state"], "off");
    assert!(rig.receiver.search_addr().is_none());

    let app = rig.enable().await;
    let (_, v) = rig.api("GET", "/api/v1/receivers/dlna", None).await;
    assert_eq!(v["state"], "waiting", "{v}");
    assert_eq!(v["port"], app.port);

    // Found and described.
    let search = rig.receiver.search_addr().unwrap();
    let hits = tokio::task::spawn_blocking(move || {
        ssdp::search(search, Duration::from_millis(400)).unwrap()
    })
    .await
    .unwrap();
    assert_eq!(hits.len(), 1);
    let location = Url::parse(&hits[0].location).unwrap();
    assert_eq!(location.port, app.port);
    let l = location.clone();
    let doc = tokio::task::spawn_blocking(move || http::get_xml(&l).unwrap())
        .await
        .unwrap();
    let d = audio_ninja::sink::dlna::parse_description(&doc, &location).unwrap();
    assert_eq!((d.name.as_str(), &d.udn), ("Den", &hits[0].udn));

    // Our own search for speakers leaves it out.
    let speakers = DlnaServer::new(StreamHub::new(rig.audio.clock()), search);
    let found = tokio::task::spawn_blocking(move || {
        speakers.search().unwrap();
        speakers.statuses().len()
    })
    .await
    .unwrap();
    assert_eq!(found, 0, "it must not list itself as a speaker");

    // Played to.
    assert_eq!(app.state().await, "NO_MEDIA_PRESENT");
    assert_eq!(app.play().await, Err(701));
    let url = format!("{}/long.wav", phone.base);
    app.set(&url, &didl("Song", "0:00:30.000")).await.unwrap();
    assert_eq!(app.state().await, "STOPPED");
    assert_eq!(rig.audio.snapshot().load_seq, 0, "nothing until Play");
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    let snap = rig.audio.snapshot();
    assert_eq!(snap.state, PlayState::Playing);
    assert_eq!(rig.stream_url(), Some(url.clone()));
    let (_, v) = rig.api("GET", "/api/v1/receivers", None).await;
    assert_eq!(v["receivers"][0]["state"], "active");
    assert_eq!(v["active"]["receiver"], "dlna");
    assert_eq!(v["active"]["track"]["title"], "Song");
    assert_eq!(v["active"]["track"]["artist"], "The Band");
    assert_eq!(v["active"]["sender"]["address"], "127.0.0.1");

    // Paused from the phone, and shown when paused here.
    app.call(AVT, "Pause", &[]).await.unwrap();
    assert_eq!(app.state().await, "PAUSED_PLAYBACK");
    assert_eq!(rig.audio.snapshot().state, PlayState::Paused);
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    assert_eq!(
        phone.fetches.load(Ordering::SeqCst),
        1,
        "resumed, not fetched again"
    );
    rig.api("POST", "/api/v1/transport/pause", None).await;
    app.wait_for("PAUSED_PLAYBACK").await;

    // Seek: while paused it waits there; Play goes on from there.
    app.call(AVT, "Seek", &[("Unit", "REL_TIME"), ("Target", "0:00:20")])
        .await
        .unwrap();
    assert_eq!(app.state().await, "PAUSED_PLAYBACK");
    assert_eq!(app.position().await, "0:00:20.000");
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    let at = app.position().await;
    assert!(
        at.as_str() >= "0:00:20.000" && at.as_str() < "0:00:23",
        "{at}"
    );
    let seek = |target: &'static str| async move {
        app.call(AVT, "Seek", &[("Unit", "REL_TIME"), ("Target", target)])
            .await
    };
    assert_eq!(seek("0:01:00").await, Err(711), "past the end");
    assert_eq!(seek("soon").await, Err(711));
    seek("0:00:05").await.unwrap();
    app.wait_for("PLAYING").await;
    let at = app.position().await;
    assert!(
        at.as_str() >= "0:00:05.000" && at.as_str() < "0:00:08",
        "{at}"
    );

    // Volume and mute.
    assert_eq!(app.volume().await, "100");
    app.call(
        RC,
        "SetVolume",
        &[("Channel", "Master"), ("DesiredVolume", "50")],
    )
    .await
    .unwrap();
    assert_eq!(app.volume().await, "50");
    assert!((rig.audio.snapshot().processing.volume_db + 12.04).abs() < 0.01);
    app.call(
        RC,
        "SetMute",
        &[("Channel", "Master"), ("DesiredMute", "1")],
    )
    .await
    .unwrap();
    assert_eq!(rig.audio.snapshot().processing.volume_gain(), 0.0);
    assert_eq!(app.volume().await, "50");
    app.call(
        RC,
        "SetMute",
        &[("Channel", "Master"), ("DesiredMute", "0")],
    )
    .await
    .unwrap();
    assert!((rig.audio.snapshot().processing.volume_db + 12.04).abs() < 0.01);
    assert_eq!(
        app.call(
            RC,
            "SetVolume",
            &[("Channel", "Master"), ("DesiredVolume", "101")]
        )
        .await,
        Err(402)
    );

    app.call(AVT, "Stop", &[]).await.unwrap();
    assert_eq!(app.state().await, "STOPPED");
    assert_eq!(rig.audio.snapshot().state, PlayState::Stopped);
    assert_eq!(app.position().await, "0:00:00.000");
    assert_eq!(app.call(AVT, "Pause", &[]).await, Err(701));
}

/// Tracks end, the next one starts at once while playing, and what cannot
/// be fetched is reported.
#[tokio::test(flavor = "multi_thread")]
async fn test_tracks_end_change_and_fail() {
    let rig = rig().await;
    let phone = phone().await;
    let app = rig.enable().await;

    // Sent without a length: it still ends, and is not fetched again.
    app.set(&format!("{}/short.wav", phone.base), "")
        .await
        .unwrap();
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    app.wait_for("STOPPED").await;
    assert_eq!(phone.fetches.load(Ordering::SeqCst), 1);

    // A new URL while playing goes on without another Play.
    app.set(&format!("{}/away", phone.base), "").await.unwrap();
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    let other = format!("{}/other.wav", phone.base);
    app.set(&other, "").await.unwrap();
    app.wait_for("PLAYING").await;
    assert_eq!(rig.stream_url(), Some(other));

    // A missing file: stopped, with an error, and the old track is not
    // left playing.
    app.set(&format!("{}/gone.wav", phone.base), "")
        .await
        .unwrap();
    app.wait_for("STOPPED").await;
    let info = app.call(AVT, "GetTransportInfo", &[]).await.unwrap();
    assert_eq!(
        info.child_text("CurrentTransportStatus").as_deref(),
        Some("ERROR_OCCURRED")
    );
    rig.wait_until_quiet().await;

    // Stop right after Play wins over the fetch.
    app.set(&format!("{}/long.wav", phone.base), "")
        .await
        .unwrap();
    app.play().await.unwrap();
    app.call(AVT, "Stop", &[]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(app.state().await, "STOPPED");
    assert_ne!(rig.audio.snapshot().state, PlayState::Playing);

    for bad in ["file:///etc/passwd", "ftp://127.0.0.1/x", "nonsense"] {
        assert_eq!(app.set(bad, "").await, Err(716), "{bad}");
    }
}

/// Last sender wins by default; `keep_playing` refuses a sender while
/// something else plays.
#[tokio::test(flavor = "multi_thread")]
async fn test_takeover_policy() {
    let rig = rig().await;
    let phone = phone().await;
    let app = rig.enable().await;
    let url = format!("{}/long.wav", phone.base);

    rig.play_a_file_here().await;
    app.set(&url, "").await.unwrap();
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    assert_eq!(rig.stream_url(), Some(url.clone()), "the phone took over");

    // Something played here takes over from the phone, which sees it.
    rig.play_a_file_here().await;
    app.wait_for("STOPPED").await;
    let (_, v) = rig.api("GET", "/api/v1/receivers", None).await;
    assert_eq!(v["active"], Value::Null);
    // Stop from the phone leaves it alone.
    app.call(AVT, "Stop", &[]).await.unwrap();
    assert_eq!(rig.audio.snapshot().state, PlayState::Playing);

    let (code, v) = rig
        .api(
            "POST",
            "/api/v1/receivers",
            Some(json!({ "policy": "keep_playing" })),
        )
        .await;
    assert_eq!(
        (code, &v["policy"]),
        (StatusCode::OK, &json!("keep_playing"))
    );
    assert_eq!(app.set(&url, "").await, Err(715));
    assert_eq!(app.play().await, Err(705));
    assert!(rig.stream_url().is_none());

    // Once that is paused, the phone may start, and may change its own.
    rig.api("POST", "/api/v1/transport/pause", None).await;
    rig.wait_until_quiet().await;
    app.set(&url, "").await.unwrap();
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    app.set(&format!("{}/other.wav", phone.base), "")
        .await
        .unwrap();
    app.wait_for("PLAYING").await;

    let (code, _) = rig
        .api(
            "POST",
            "/api/v1/receivers",
            Some(json!({ "policy": "first" })),
        )
        .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_the_cover_is_fetched_from_the_sender() {
    let rig = rig().await;
    let phone = phone().await;
    let app = rig.enable().await;
    let art = format!(
        "<upnp:albumArtURI>{}/cover</upnp:albumArtURI></item>",
        phone.base
    );
    let with_art = didl("Song", "0:00:30.000").replace("</item>", &art);
    let url = format!("{}/long.wav", phone.base);
    app.set(&url, &with_art).await.unwrap();
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    let cover = || {
        let (track, cover) = rig.state.receivers.playing(&rig.audio.snapshot())?;
        assert_eq!(track.artist.as_deref(), Some("The Band"));
        cover
    };
    let until = Instant::now() + Duration::from_secs(5);
    while cover().is_none() {
        assert!(Instant::now() < until, "no cover");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The next track has none.
    let next = format!("{}/other.wav", phone.base);
    app.set(&next, &didl("Next", "0:00:30.000")).await.unwrap();
    app.play().await.unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while rig.stream_url() != Some(next.clone()) || cover().is_some() {
        assert!(Instant::now() < until, "the old cover stays");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// An app that subscribed is told what changes, in order.
#[tokio::test(flavor = "multi_thread")]
async fn test_events() {
    let rig = rig().await;
    let phone = phone().await;
    let app = rig.enable().await;
    let subscribe = |callback: String| {
        raw(
            app.port,
            format!(
                "SUBSCRIBE /dlna/AVTransport/event HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\
CALLBACK: <{callback}>\r\nNT: upnp:event\r\nTIMEOUT: Second-300\r\nConnection: close\r\n\r\n",
                app.port
            ),
        )
    };
    // Events never go to a third party.
    let r = subscribe("http://192.0.2.7/events".into()).await;
    assert!(r.starts_with("HTTP/1.1 412"), "{r}");

    let r = subscribe(format!("{}/events", phone.base)).await;
    assert!(r.starts_with("HTTP/1.1 200"), "{r}");
    assert!(r.to_lowercase().contains("timeout: second-300"), "{r}");
    let sid = r
        .lines()
        .find_map(|l| l.strip_prefix("sid: "))
        .unwrap()
        .trim()
        .to_string();

    app.set(&format!("{}/long.wav", phone.base), "")
        .await
        .unwrap();
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    let until = Instant::now() + Duration::from_secs(5);
    let events = loop {
        let e = phone.events.lock().unwrap().clone();
        if e.last().is_some_and(|l| l.contains("\"PLAYING\"")) {
            break e;
        }
        assert!(Instant::now() < until, "{e:#?}");
        tokio::time::sleep(Duration::from_millis(30)).await;
    };
    assert!(events[0].starts_with("0 ") && events[0].contains("NO_MEDIA_PRESENT"));
    for (i, e) in events.iter().enumerate() {
        assert!(e.starts_with(&format!("{i} ")), "in order: {events:#?}");
    }
    assert!(events.last().unwrap().contains("CurrentTransportActions"));

    let end = |method: &str, sid: &str| {
        raw(
            app.port,
            format!(
                "{method} /dlna/AVTransport/event HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\
SID: {sid}\r\nConnection: close\r\n\r\n",
                app.port
            ),
        )
    };
    assert!(
        end("SUBSCRIBE", &sid).await.starts_with("HTTP/1.1 200"),
        "renewed"
    );
    assert!(end("UNSUBSCRIBE", &sid).await.starts_with("HTTP/1.1 200"));
    assert!(end("SUBSCRIBE", &sid).await.starts_with("HTTP/1.1 412"));
}

/// The port serves the renderer to apps, and nothing to web pages; the API
/// is not on it.
#[tokio::test(flavor = "multi_thread")]
async fn test_what_the_port_refuses() {
    let rig = rig().await;
    let app = rig.enable().await;
    let get = |path: &str, headers: String| {
        raw(
            app.port,
            format!("GET {path} HTTP/1.1\r\n{headers}Connection: close\r\n\r\n"),
        )
    };
    let host = format!("Host: 127.0.0.1:{}\r\n", app.port);
    let d = "/dlna/description.xml";
    assert!(get(d, host.clone()).await.starts_with("HTTP/1.1 200"));
    assert!(get("/dlna/AVTransport/scpd.xml", host.clone())
        .await
        .contains("SetAVTransportURI"));
    for bad in [
        format!("{host}Origin: http://evil.example\r\n"),
        format!("Host: evil.example:{}\r\n", app.port),
    ] {
        assert!(
            get(d, bad.clone()).await.starts_with("HTTP/1.1 403"),
            "{bad}"
        );
    }
    for path in [
        "/api/v1/status",
        "/api/v1/receivers",
        "/dlna/Other/scpd.xml",
    ] {
        assert!(
            get(path, host.clone()).await.starts_with("HTTP/1.1 404"),
            "{path}"
        );
    }
}

/// Turning it off frees the port and stops what it played; name, port,
/// policy and identity are kept.
#[tokio::test(flavor = "multi_thread")]
async fn test_settings_are_kept_and_off_means_off() {
    let first = rig().await;
    let phone = phone().await;
    let app = first.enable().await;
    let udn = |rig: &Rig| {
        rig.state
            .config_view()
            .unwrap()
            .config
            .receivers
            .get("dlna")
            .identity
            .unwrap()
    };
    let identity = udn(&first);

    app.set(&format!("{}/long.wav", phone.base), "")
        .await
        .unwrap();
    app.play().await.unwrap();
    app.wait_for("PLAYING").await;
    app.call(
        RC,
        "SetVolume",
        &[("Channel", "Master"), ("DesiredVolume", "50")],
    )
    .await
    .unwrap();
    app.call(
        RC,
        "SetMute",
        &[("Channel", "Master"), ("DesiredMute", "1")],
    )
    .await
    .unwrap();
    let (code, v) = first
        .api(
            "POST",
            "/api/v1/receivers/dlna",
            Some(json!({ "enabled": false })),
        )
        .await;
    assert_eq!((code, &v["state"]), (StatusCode::OK, &json!("off")));
    let snap = first.audio.snapshot();
    assert_ne!(snap.state, PlayState::Playing);
    assert!(
        (snap.processing.volume_db + 12.04).abs() < 0.01,
        "not left muted"
    );
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", app.port))
        .await
        .is_err());

    // On again: the same device, on the same port.
    let on = Some(json!({ "enabled": true }));
    let (code, v) = first.api("POST", "/api/v1/receivers/dlna", on).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!((&v["port"], &v["name"]), (&json!(app.port), &json!("Den")));
    assert_eq!(udn(&first), identity);

    // A port in use is refused, and the receiver runs on as it was.
    let taken = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let (code, v) = first
        .api(
            "POST",
            "/api/v1/receivers/dlna",
            Some(json!({ "port": port })),
        )
        .await;
    assert_eq!(code, StatusCode::CONFLICT, "{v}");
    let (_, v) = first.api("GET", "/api/v1/receivers/dlna", None).await;
    assert_eq!(
        (&v["port"], &v["state"]),
        (&json!(app.port), &json!("waiting"))
    );

    for bad in [json!({"name": " "}), json!({"port": 0})] {
        let (code, _) = first.api("POST", "/api/v1/receivers/dlna", Some(bad)).await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
    }
    let (code, _) = first
        .api("POST", "/api/v1/receivers/tape", Some(json!({})))
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    // After a restart.
    let off = Some(json!({ "enabled": false }));
    first.api("POST", "/api/v1/receivers/dlna", off).await;
    let store = ConfigStore::new(first.dir.path().join("daemon.toml"));
    let mut saved = store.load().unwrap().unwrap();
    assert!((saved.processing.volume_db + 12.04).abs() < 0.01);
    saved.receivers.each.get_mut("dlna").unwrap().enabled = true;
    store.save(&saved).unwrap();
    let second = rig_in(first.dir).await;
    second.state.restore().await;
    let (_, v) = second.api("GET", "/api/v1/receivers/dlna", None).await;
    assert_eq!(
        (&v["state"], &v["name"]),
        (&json!("waiting"), &json!("Den")),
        "{v}"
    );
    assert_eq!(udn(&second), identity);
}

/// URLs from another device must not reach this computer's own services.
/// (The tests' own senders are on loopback, which may.)
#[tokio::test(flavor = "multi_thread")]
async fn test_senders_cannot_reach_into_this_computer() {
    use audio_ninja::sink::http_stream::local_ip_toward;
    use audio_ninja_daemon::netstream::open_for_sender;
    use std::net::IpAddr;

    let phone = phone().await;
    let elsewhere: IpAddr = "192.168.1.9".parse().unwrap();
    let here: IpAddr = "127.0.0.1".parse().unwrap();
    let port = phone.base.rsplit(':').next().unwrap().to_string();
    let open = |url: String, sender: IpAddr| async move {
        let rt = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || open_for_sender(&url, sender, true, 0, rt).map(|_| ()))
            .await
            .unwrap()
    };
    for host in [
        "127.0.0.1",
        "127.1",
        "0x7f000001",
        "[::1]",
        "0.0.0.0",
        "localhost",
    ] {
        let url = format!("http://{host}:{port}/long.wav");
        assert!(open(url, elsewhere).await.is_err(), "{host}");
    }
    assert_eq!(phone.fetches.load(Ordering::SeqCst), 0, "nothing was asked");
    assert_eq!(open(format!("{}/long.wav", phone.base), here).await, Ok(()));

    // Nor through a redirect: fetched from this computer's address on the
    // network, which another device may ask for, but sent on to loopback.
    let Ok(IpAddr::V4(lan)) = local_ip_toward(elsewhere) else {
        return;
    };
    if lan.is_loopback() || lan.is_unspecified() {
        return;
    }
    let asked = Arc::new(AtomicUsize::new(0));
    let (count, to) = (asked.clone(), format!("{}/long.wav", phone.base));
    let app = Router::new()
        .route(
            "/away",
            get(move || async move {
                count.fetch_add(1, Ordering::SeqCst);
                Redirect::to(&to)
            }),
        )
        .into_make_service();
    let listener = tokio::net::TcpListener::bind((lan, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let before = phone.fetches.load(Ordering::SeqCst);
    assert!(open(format!("http://{addr}/away"), elsewhere)
        .await
        .is_err());
    assert!(asked.load(Ordering::SeqCst) > 0, "the redirect was served");
    assert_eq!(phone.fetches.load(Ordering::SeqCst), before);
}
