// SPDX-License-Identifier: Apache-2.0

//! Network streams and the play queue against a local test HTTP server:
//! an Icecast-style live stream (ICY metadata, then a dropped connection),
//! a file served with a length, and a missing page.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::routing::{delete, get, post};
use axum::{
    body::Body,
    http::{Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::{ConfigStore, DaemonConfig};
use audio_ninja_daemon::{api, netstream, queue, saved_playlists, AppState, OutputKind};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../core/tests/fixtures")
        .join(name)
}

fn app(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/v1/transport/load-url",
            post(netstream::load_url_route),
        )
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route("/api/v1/transport/seek", post(api::transport_seek))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .route(
            "/api/v1/queue",
            get(queue::get_queue).post(queue::add).delete(queue::clear),
        )
        .route("/api/v1/queue/mode", post(queue::mode))
        .route("/api/v1/queue/move", post(queue::move_item))
        .route("/api/v1/queue/play", post(queue::play))
        .route("/api/v1/queue/next", post(queue::next))
        .route("/api/v1/queue/previous", post(queue::previous))
        .route("/api/v1/queue/{id}", delete(queue::remove))
        .merge(saved_playlists::routes())
        .with_state(state)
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

/// Insert an ICY block naming `title` after the first `metaint` bytes, and
/// empty blocks after the rest.
fn with_icy(audio: &[u8], metaint: usize, title: &str) -> Vec<u8> {
    let meta = format!("StreamTitle='{title}';");
    let blocks = meta.len().div_ceil(16);
    let mut block = vec![blocks as u8];
    block.extend_from_slice(meta.as_bytes());
    block.resize(1 + blocks * 16, 0);
    let mut out = Vec::new();
    for (i, chunk) in audio.chunks(metaint).enumerate() {
        out.extend_from_slice(chunk);
        if chunk.len() == metaint {
            out.extend_from_slice(if i == 0 { &block } else { &[0u8] });
        }
    }
    out
}

/// A test HTTP server. `/live` is Icecast-like (no length, ICY metadata)
/// and closes the connection after half a second of audio; `/tone.mp3` and
/// `/tone.ogg` are files with a length; the playlists are in [`playlist`];
/// anything else is a 404.
struct TestServer {
    base: String,
    live_connections: Arc<AtomicUsize>,
}

/// The type and text of a playlist, as stations serve them.
fn playlist(path: &str) -> Option<(&'static str, &'static str)> {
    Some(match path {
        // A mirror that is gone, then one that isn't, relative to the file.
        "/listen.pls" => (
            "audio/x-scpls",
            "[playlist]\nNumberOfEntries=2\nFile1=/missing\nTitle1=Test FM\nFile2=live\n",
        ),
        // Without a type that says so, and by way of the other one.
        "/listen.m3u" => (
            "text/plain",
            "#EXTM3U\r\n#EXTINF:-1,Test FM\r\nlisten.pls\r\n",
        ),
        "/song.m3u" => ("audio/x-mpegurl", "/tone.mp3\n"),
        "/disk.m3u" => ("audio/x-mpegurl", "file:///etc/passwd\nC:\\Music\\a.mp3\n"),
        "/gone.m3u" => ("audio/x-mpegurl", "/missing\n/also-missing\n"),
        "/loop.m3u" => ("audio/x-mpegurl", "/loop.m3u\n"),
        "/hls.m3u8" => (
            "application/vnd.apple.mpegurl",
            "#EXTM3U\n#EXT-X-TARGETDURATION:10\n#EXTINF:10,\n1.ts\n",
        ),
        "/page.m3u" => ("text/html", "<!DOCTYPE html><title>Sign in</title>"),
        _ => return None,
    })
}

async fn test_server() -> TestServer {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let live_connections = Arc::new(AtomicUsize::new(0));
    let count = live_connections.clone();
    let mp3 = std::fs::read(fixture("tone.mp3")).unwrap();
    let ogg = std::fs::read(fixture("tone.ogg")).unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let (mp3, ogg, count) = (mp3.clone(), ogg.clone(), count.clone());
            tokio::spawn(async move {
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let req = String::from_utf8_lossy(&req).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let wants_icy = req.to_ascii_lowercase().contains("icy-metadata: 1");
                let (head, body) = match path.as_str() {
                    "/live" => {
                        let n = count.fetch_add(1, Ordering::SeqCst);
                        let title = if n == 0 { "Artist - Song" } else { "Next Song" };
                        let body = if wants_icy {
                            with_icy(&mp3, 1000, title)
                        } else {
                            mp3.clone()
                        };
                        let icy = if wants_icy {
                            "icy-metaint: 1000\r\n"
                        } else {
                            ""
                        };
                        (
                            format!(
                                "HTTP/1.0 200 OK\r\nContent-Type: audio/mpeg\r\n\
                                 icy-name: Test FM\r\n{icy}\r\n"
                            ),
                            body,
                        )
                    }
                    "/tone.mp3" | "/tone.ogg" => {
                        let (ct, body) = if path.ends_with("mp3") {
                            ("audio/mpeg", mp3)
                        } else {
                            ("audio/ogg", ogg)
                        };
                        (
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\n\
                                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            ),
                            body,
                        )
                    }
                    other if playlist(other).is_some() => {
                        let (ct, text) = playlist(other).unwrap();
                        (
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\n\
                                 Connection: close\r\n\r\n"
                            ),
                            text.into(),
                        )
                    }
                    _ => (
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\
                         Connection: close\r\n\r\n"
                            .to_string(),
                        Vec::new(),
                    ),
                };
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&body).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    TestServer {
        base,
        live_connections,
    }
}

/// Poll playback status until `done` holds; fails after `limit`.
async fn wait_for(app: &Router, limit: Duration, done: impl Fn(&Value) -> bool) -> Value {
    let give_up = Instant::now() + limit;
    loop {
        let (_, v) = send(app, "GET", "/api/v1/transport/playback-status", None).await;
        if done(&v) {
            return v;
        }
        assert!(Instant::now() < give_up, "timed out; last status: {v}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn icecast_stream_plays_with_titles_and_reconnects() {
    let server = test_server().await;
    let app = app(AppState::new(OutputKind::Null));
    let url = format!("{}/live", server.base);

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/transport/load-url",
        Some(json!({ "url": url, "buffer_ms": 200 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["codec"], "mp3");
    assert_eq!(body["sample_rate"], 44_100);
    assert_eq!(body["stream"]["station"], "Test FM");

    let (status, _) = send(&app, "POST", "/api/v1/transport/play", None).await;
    assert_eq!(status, StatusCode::OK);

    // The ICY title is read and the stream plays.
    let v = wait_for(&app, Duration::from_secs(10), |v| {
        v["stream"]["title"].is_string() && v["position"].as_u64().unwrap_or(0) > 4_410
    })
    .await;
    assert_eq!(v["transport_state"], "Playing");
    assert_eq!(v["stream"]["url"], url);

    // The server closes after half a second of audio: the stream connects
    // again and carries on with the next title.
    let v = wait_for(&app, Duration::from_secs(15), |v| {
        v["stream"]["reconnects"].as_u64().unwrap_or(0) >= 1 && v["stream"]["title"] == "Next Song"
    })
    .await;
    assert!(server.live_connections.load(Ordering::SeqCst) >= 2, "{v}");

    // A stream cannot seek.
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/transport/seek",
        Some(json!({ "position": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    send(&app, "POST", "/api/v1/transport/stop", None).await;
}

async fn load(app: &Router, url: &str) -> (StatusCode, Value) {
    let body = json!({ "url": url, "buffer_ms": 200 });
    send(app, "POST", "/api/v1/transport/load-url", Some(body)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_playlist_plays_the_station_it_leads_to() {
    let server = test_server().await;
    let app = app(AppState::new(OutputKind::Null));
    for list in ["listen.pls", "listen.m3u"] {
        let url = format!("{}/{list}", server.base);
        let before = server.live_connections.load(Ordering::SeqCst);
        let (status, body) = load(&app, &url).await;
        assert_eq!(status, StatusCode::OK, "{list}: {body}");
        assert_eq!(body["stream"]["station"], "Test FM");
        // Under the address it was given, and again after a lost connection.
        assert_eq!(body["stream"]["url"], url);
        send(&app, "POST", "/api/v1/transport/play", None).await;
        let v = wait_for(&app, Duration::from_secs(15), |v| {
            v["stream"]["reconnects"].as_u64().unwrap_or(0) >= 1
                && v["position"].as_u64().unwrap_or(0) > 22_050
        })
        .await;
        assert!(
            server.live_connections.load(Ordering::SeqCst) >= before + 2,
            "{v}"
        );
    }

    // In the queue too, where a song in a playlist ends like any other.
    let songs = [
        json!({ "url": format!("{}/song.m3u", server.base) }),
        json!({ "file": fixture("tone.mp3") }),
    ];
    enqueue(&app, &songs).await;
    let (status, body) = send(&app, "POST", "/api/v1/queue/play", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    wait_for(&app, Duration::from_secs(10), |v| v["file"].is_string()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_playlist_that_leads_nowhere_says_why() {
    let server = test_server().await;
    let app = app(AppState::new(OutputKind::Null));
    for (list, why) in [
        ("disk.m3u", "only http and https"),
        ("gone.m3u", "404"),
        ("loop.m3u", "only leads to other playlists"),
        ("hls.m3u8", "HLS"),
        ("page.m3u", "web page"),
    ] {
        let (status, body) = load(&app, &format!("{}/{list}", server.base)).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{list}: {body}");
        let error = body["error"].as_str().unwrap();
        assert!(error.contains(why), "{list}: {error}");
    }
}

/// What another device sends is fetched from nowhere but the address it sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sender_cannot_use_a_playlist() {
    let server = test_server().await;
    let url = format!("{}/song.m3u", server.base);
    let rt = tokio::runtime::Handle::current();
    let opened = tokio::task::spawn_blocking(move || {
        netstream::open_for_sender(&url, "127.0.0.1".parse().unwrap(), true, 0, rt).map(|_| ())
    });
    assert!(opened.await.unwrap().is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn load_url_refuses_bad_requests() {
    let server = test_server().await;
    let app = app(AppState::new(OutputKind::Null));

    for (body, want) in [
        (
            json!({ "url": "ftp://example.com/a.mp3" }),
            StatusCode::BAD_REQUEST,
        ),
        (json!({ "url": "not a url" }), StatusCode::BAD_REQUEST),
        (
            json!({ "url": format!("{}/live", server.base), "buffer_ms": 50 }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "url": format!("{}/missing", server.base) }),
            StatusCode::BAD_GATEWAY,
        ),
    ] {
        let (status, resp) = send(
            &app,
            "POST",
            "/api/v1/transport/load-url",
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, want, "{body} -> {resp}");
        assert!(resp["error"].is_string());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_moves_on_at_the_end_of_each_track() {
    let server = test_server().await;
    let app = app(AppState::new(OutputKind::Null));

    // A file, a URL with a length, and another file.
    let items = [
        json!({ "file": fixture("tone.mp3"), "title": "One" }),
        json!({ "url": format!("{}/tone.ogg", server.base) }),
        json!({ "file": fixture("tone-alac.m4a") }),
    ];
    let mut ids = Vec::new();
    for item in items {
        let (status, body) = send(&app, "POST", "/api/v1/queue", Some(item)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        ids.push(body["item"]["id"].as_str().unwrap().to_string());
    }

    let (status, body) = send(&app, "POST", "/api/v1/queue/play", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["playing"]["id"], ids[0].as_str());

    // Each tone is half a second; the queue loads and plays the next one
    // when the last ends.
    let give_up = Instant::now() + Duration::from_secs(20);
    let mut seen = vec![0usize];
    loop {
        let (_, q) = send(&app, "GET", "/api/v1/queue", None).await;
        let i = q["current_index"].as_u64().map(|i| i as usize);
        if let Some(i) = i {
            if seen.last() != Some(&i) {
                seen.push(i);
            }
        }
        let (_, st) = send(&app, "GET", "/api/v1/transport/playback-status", None).await;
        if i == Some(2) && st["transport_state"] == "Stopped" {
            break;
        }
        assert!(Instant::now() < give_up, "queue stuck: {q} {st}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(seen, vec![0, 1, 2]);

    // Next past the end is refused; previous goes back one.
    let (status, _) = send(&app, "POST", "/api/v1/queue/next", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, body) = send(&app, "POST", "/api/v1/queue/previous", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["playing"]["id"], ids[1].as_str());
    send(&app, "POST", "/api/v1/transport/stop", None).await;
}

async fn enqueue(app: &Router, items: &[Value]) {
    for item in items {
        let (status, body) = send(app, "POST", "/api/v1/queue", Some(item.clone())).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
}

/// Files get moved and stations go away: the music goes on after them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_skips_what_it_cannot_load() {
    let server = test_server().await;
    let app = app(AppState::new(OutputKind::Null));
    let gone = json!({ "file": "/nowhere/gone.flac" });
    let no_page = json!({ "url": format!("{}/missing", server.base) });
    let tone = json!({ "file": fixture("tone.mp3") });
    // Long enough to press next while it plays.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("long.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut wav = hound::WavWriter::create(&path, spec).unwrap();
    (0..3 * 48_000).for_each(|_| wav.write_sample(0i16).unwrap());
    wav.finalize().unwrap();
    let long = json!({ "file": path });
    let items = [&tone, &gone, &no_page, &long, &gone, &long, &gone, &gone];
    enqueue(&app, &items.map(Value::clone)).await;

    // At the end of a track.
    let (status, body) = send(&app, "POST", "/api/v1/queue/play", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let on = |want: u64| {
        let app = app.clone();
        async move {
            let give_up = Instant::now() + Duration::from_secs(10);
            loop {
                let (_, q) = send(&app, "GET", "/api/v1/queue", None).await;
                if q["current_index"] == want {
                    return;
                }
                assert!(Instant::now() < give_up, "never got to {want}: {q}");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    };
    on(3).await;
    let playing = |v: &Value| v["transport_state"] == "Playing";
    wait_for(&app, Duration::from_secs(5), playing).await;

    // And when somebody presses next.
    let (status, body) = send(&app, "POST", "/api/v1/queue/next", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["queue"]["current_index"], 5);

    // Nothing after it can be played: that says why, and it plays on.
    let (status, body) = send(&app, "POST", "/api/v1/queue/next", None).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    let error = body["error"].as_str().unwrap();
    assert!(error.contains("gone.flac"), "{error}");
    let (_, q) = send(&app, "GET", "/api/v1/queue", None).await;
    assert_eq!(q["current_index"], 5);
    // At its end, the queue ends too, on the last one it tried.
    on(7).await;
    let (_, st) = send(&app, "GET", "/api/v1/transport/playback-status", None).await;
    assert_eq!(st["transport_state"], "Stopped");
}

/// Wait until the queue's current item is the one at `want`.
async fn until_at(app: &Router, want: u64) {
    let give_up = Instant::now() + Duration::from_secs(10);
    loop {
        let (_, q) = send(app, "GET", "/api/v1/queue", None).await;
        if q["current_index"] == want {
            return;
        }
        assert!(Instant::now() < give_up, "never got to {want}: {q}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn set_mode(app: &Router, mode: Value) -> Value {
    let (status, q) = send(app, "POST", "/api/v1/queue/mode", Some(mode)).await;
    assert_eq!(status, StatusCode::OK, "{q}");
    q
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_repeats_one_item_or_all_of_them() {
    let state = AppState::new(OutputKind::Null);
    let app = app(state.clone());
    let loads = || async { state.engine.read().await.audio().snapshot().load_seq };
    let gone = json!({ "file": "/nowhere/gone.flac" });
    let tone = json!({ "file": fixture("tone.mp3") });
    enqueue(&app, &[gone.clone(), tone.clone(), tone, gone]).await;
    let q = set_mode(&app, json!({ "repeat": "one" })).await;
    assert_eq!(
        (&q["repeat"], &q["shuffle"]),
        (&json!("one"), &json!(false))
    );

    // Half a second each time: it begins again by itself.
    let id = |q: &Value, i: usize| q["items"][i]["id"].clone();
    let second = json!({ "id": id(&q, 1) });
    let (status, body) = send(&app, "POST", "/api/v1/queue/play", Some(second)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first_load = loads().await;
    let give_up = Instant::now() + Duration::from_secs(10);
    while loads().await < first_load + 2 {
        assert!(Instant::now() < give_up, "it did not repeat");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (_, q) = send(&app, "GET", "/api/v1/queue", None).await;
    assert_eq!(q["current_index"], 1);

    // Next still goes on, and nothing starts over after the last one.
    let (status, body) = send(&app, "POST", "/api/v1/queue/next", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["queue"]["current_index"], 2);
    let (status, _) = send(&app, "POST", "/api/v1/queue/next", None).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);

    // All of them: past what can't be played at the end and at the start.
    set_mode(&app, json!({ "repeat": "all" })).await;
    until_at(&app, 1).await;
    until_at(&app, 2).await;
    until_at(&app, 1).await;
    // By hand too, from the last one that plays.
    set_mode(&app, json!({ "repeat": "one" })).await;
    let last = json!({ "id": id(&q, 2) });
    send(&app, "POST", "/api/v1/queue/play", Some(last)).await;
    set_mode(&app, json!({ "repeat": "all" })).await;
    let (status, body) = send(&app, "POST", "/api/v1/queue/next", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["queue"]["current_index"], 1);
    send(&app, "POST", "/api/v1/transport/stop", None).await;

    let bad = json!({ "repeat": "twice" });
    let (status, _) = send(&app, "POST", "/api/v1/queue/mode", Some(bad)).await;
    assert!(status.is_client_error());
}

/// A queue that repeats and has nothing left to play stops.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_repeating_queue_of_missing_files_gives_up() {
    let app = app(AppState::new(OutputKind::Null));
    let gone = json!({ "file": "/nowhere/gone.flac" });
    enqueue(&app, &[gone.clone(), gone.clone(), gone]).await;
    set_mode(&app, json!({ "repeat": "all", "shuffle": true })).await;
    let next = send(&app, "POST", "/api/v1/queue/next", None);
    let (status, _) = tokio::time::timeout(Duration::from_secs(10), next)
        .await
        .expect("it goes round for ever");
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}

fn titles(list: &Value) -> Vec<&str> {
    let items = list["items"].as_array().unwrap();
    let title = |i: &Value| i["title"].as_str().unwrap_or("").len();
    assert!(items.iter().all(|i| title(i) > 0), "{list}");
    items.iter().map(|i| i["title"].as_str().unwrap()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_playlist_is_saved_changed_and_played() {
    let dir = tempfile::tempdir().unwrap();
    let setup = dir.path().join("daemon.toml");
    let daemon = || async {
        let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&setup));
        state.restore().await;
        app(state)
    };
    let a = daemon().await;
    let post = |path: &str, body: Value| {
        let (a, path) = (a.clone(), format!("/api/v1{path}"));
        async move { send(&a, "POST", &path, Some(body)).await }
    };
    let name = json!({ "name": "Road trip" });
    let (status, _) = post("/playlists", name.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "the queue is empty");

    let tone = |title: &str| json!({ "file": fixture("tone.mp3"), "title": title });
    enqueue(&a, &[tone("One"), tone("Two"), tone("Three")]).await;
    // Saved in the order from before the mix.
    set_mode(&a, json!({ "shuffle": true })).await;
    let (status, saved) = post("/playlists", name.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    assert_eq!(
        (&saved["id"], &saved["item_count"]),
        (&json!("road-trip"), &json!(3))
    );
    set_mode(&a, json!({ "shuffle": false })).await;

    // The same name only when asked for.
    let (status, body) = post("/playlists", json!({ "name": "road TRIP" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let again = json!({ "name": "Road trip", "replace": true });
    let (status, body) = post("/playlists", again).await;
    assert_eq!((status, &body["id"]), (StatusCode::OK, &json!("road-trip")));
    for bad in ["", " ", "a\nb", &"x".repeat(65)] {
        let (status, _) = post("/playlists", json!({ "name": bad, "empty": true })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?}");
    }

    // Change it.
    let (status, body) = post(
        "/playlists/road-trip/items",
        json!({ "url": "https://radio.example/live", "title": "Radio", "position": 1 }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["playlist"]["item_count"], 4);
    for bad in [
        json!({}),
        json!({ "file": "/a.flac", "url": "https://radio.example/live" }),
        json!({ "url": "ftp://radio.example/live" }),
    ] {
        let (status, _) = post("/playlists/road-trip/items", bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let missing = json!({ "library": "music/nothing.flac" });
    let (status, _) = post("/playlists/road-trip/items", missing).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, list) = send(&a, "GET", "/api/v1/playlists/road-trip", None).await;
    assert_eq!(titles(&list), ["One", "Radio", "Two", "Three"]);
    let id = |i: usize| list["items"][i]["id"].as_str().unwrap().to_string();
    let (_, list) = post("/playlists/road-trip/move", json!({ "id": id(3), "to": 0 })).await;
    assert_eq!(titles(&list), ["Three", "One", "Radio", "Two"]);
    let radio = format!("/api/v1/playlists/road-trip/items/{}", id(1));
    let (status, list) = send(&a, "DELETE", &radio, None).await;
    assert_eq!(
        (status, titles(&list)),
        (StatusCode::OK, vec!["Three", "One", "Two"])
    );
    let (status, _) = send(&a, "DELETE", &radio, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = send(
        &a,
        "PUT",
        "/api/v1/playlists/road-trip",
        Some(json!({ "name": "Long road" })),
    )
    .await;
    assert_eq!(
        (status, &body["name"]),
        (StatusCode::OK, &json!("Long road"))
    );

    // It is there after a restart, and plays in place of the queue.
    let b = daemon().await;
    let (_, all) = send(&b, "GET", "/api/v1/playlists", None).await;
    assert_eq!(all["playlists"][0]["name"], "Long road");
    send(&b, "DELETE", "/api/v1/queue", None).await;
    enqueue(&b, &[tone("Old")]).await;
    let play = "/api/v1/playlists/road-trip/play";
    let (status, body) = send(&b, "POST", play, Some(json!({ "item": id(0) }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["playing"]["title"], "One");
    assert_eq!(titles(&body["queue"]), ["Three", "One", "Two"]);
    until_at(&b, 2).await;

    // Mixed, it begins with the one that was asked for, or with any.
    set_mode(&b, json!({ "shuffle": true })).await;
    let (_, body) = send(&b, "POST", play, Some(json!({ "item": id(2) }))).await;
    assert_eq!(body["playing"]["title"], "Two");
    assert_eq!(body["queue"]["current_index"], 0);
    let (status, body) = send(&b, "POST", play, None).await;
    assert_eq!(
        (status, &body["queue"]["current_index"]),
        (StatusCode::OK, &json!(0))
    );
    set_mode(&b, json!({ "shuffle": false })).await;

    // Added twice, each item is one of its own.
    let add = "/api/v1/playlists/road-trip/queue";
    let (status, body) = send(&b, "POST", add, None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let items = body["queue"]["items"].as_array().unwrap();
    let ids: std::collections::HashSet<_> = items.iter().map(|i| i["id"].as_str()).collect();
    assert_eq!((items.len(), ids.len()), (6, 6));

    // One that can't be played leaves the queue alone.
    let (_, before) = send(&b, "GET", "/api/v1/queue", None).await;
    send(&b, "POST", "/api/v1/transport/stop", None).await;
    let empty = json!({ "name": "Gone", "empty": true });
    send(&b, "POST", "/api/v1/playlists", Some(empty)).await;
    let (status, _) = send(&b, "POST", "/api/v1/playlists/gone/play", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let gone = json!({ "file": "/nowhere/gone.flac" });
    send(&b, "POST", "/api/v1/playlists/gone/items", Some(gone)).await;
    let (status, _) = send(&b, "POST", "/api/v1/playlists/gone/play", None).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let (_, after) = send(&b, "GET", "/api/v1/queue", None).await;
    assert_eq!(after["items"], before["items"]);

    let (status, _) = send(&b, "DELETE", "/api/v1/playlists/gone", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!dir.path().join("playlists/gone.toml").exists());
    for path in ["/api/v1/playlists/gone", "/api/v1/playlists/nope"] {
        let (status, _) = send(&b, "GET", path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}

/// Only the full path says which file is meant.
#[tokio::test]
async fn a_relative_path_that_is_not_there_says_so() {
    let app = app(AppState::new(OutputKind::Null));
    enqueue(&app, &[json!({ "file": "song.flac" })]).await;
    let (status, body) = send(&app, "POST", "/api/v1/queue/play", None).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let error = body["error"].as_str().unwrap();
    assert!(error.contains("full path"), "{error}");
}

#[tokio::test]
async fn queue_api_edits_and_refuses_bad_items() {
    let app = app(AppState::new(OutputKind::Null));

    for bad in [
        json!({}),
        json!({ "file": "a.flac", "url": "http://x/a.mp3" }),
        json!({ "url": "file:///etc/passwd" }),
        json!({ "file": "  " }),
    ] {
        let (status, _) = send(&app, "POST", "/api/v1/queue", Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }

    let mut ids = Vec::new();
    for f in ["a.flac", "b.flac", "c.flac"] {
        let (_, body) = send(&app, "POST", "/api/v1/queue", Some(json!({ "file": f }))).await;
        ids.push(body["item"]["id"].as_str().unwrap().to_string());
    }
    let (_, body) = send(
        &app,
        "POST",
        "/api/v1/queue",
        Some(json!({ "url": "http://radio.example/stream", "position": 0 })),
    )
    .await;
    assert_eq!(
        body["queue"]["items"][0]["url"],
        "http://radio.example/stream"
    );

    let (status, q) = send(
        &app,
        "POST",
        "/api/v1/queue/move",
        Some(json!({ "id": ids[2], "to": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(q["items"][0]["file"], "c.flac");

    let (status, q) = send(&app, "DELETE", &format!("/api/v1/queue/{}", ids[0]), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(q["items"].as_array().unwrap().len(), 3);
    let (status, _) = send(&app, "DELETE", "/api/v1/queue/nope", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A file that is not there: playing it fails and says why.
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/queue/play",
        Some(json!({ "id": ids[2] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");

    let (_, q) = send(&app, "DELETE", "/api/v1/queue", None).await;
    assert_eq!(q["items"].as_array().unwrap().len(), 0);
    let (status, _) = send(&app, "POST", "/api/v1/queue/play", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn queue_survives_a_restart_and_old_files_load_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");

    // A file written before the queue existed loads with an empty queue,
    // and its other settings are kept.
    std::fs::write(&path, "version = 2\ndefault_sink = \"null\"\nzones = []\n").unwrap();
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    state.restore().await;
    let a = app(state);
    let (_, q) = send(&a, "GET", "/api/v1/queue", None).await;
    assert_eq!(q["items"].as_array().unwrap().len(), 0);

    send(
        &a,
        "POST",
        "/api/v1/queue",
        Some(json!({ "file": "one.flac" })),
    )
    .await;
    send(
        &a,
        "POST",
        "/api/v1/queue",
        Some(json!({ "url": "https://radio.example/live", "title": "Radio" })),
    )
    .await;

    let stored: DaemonConfig = ConfigStore::new(&path).load().unwrap().unwrap();
    assert_eq!(stored.queue.items.len(), 2);
    assert_eq!(stored.default_sink.as_deref(), Some("null"));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("[[queue.items]]"), "{text}");

    // A new daemon on the same file has the same queue.
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    state.restore().await;
    let b = app(state);
    let (_, q) = send(&b, "GET", "/api/v1/queue", None).await;
    assert_eq!(q["items"][0]["file"], "one.flac");
    assert_eq!(q["items"][1]["url"], "https://radio.example/live");
    assert_eq!(q["items"][1]["title"], "Radio");
}
