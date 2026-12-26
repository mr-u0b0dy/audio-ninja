// SPDX-License-Identifier: Apache-2.0

//! What is playing and its cover, over the API: from files, a station, and
//! what may be fetched because another device said so.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::artwork::MAX_BYTES;
use audio_ninja_daemon::now_playing::{self, fetch_cover};
use audio_ninja_daemon::{api, netstream, queue, AppState, OutputKind};

const PNG: &[u8] = include_bytes!("../../core/tests/fixtures/cover.png");

fn fixture(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../core/tests/fixtures")
        .join(name)
        .display()
        .to_string()
}

fn app() -> Router {
    Router::new()
        .route("/now-playing", get(now_playing::get_now_playing))
        .route("/api/v1/now-playing/artwork", get(now_playing::get_artwork))
        .route("/load-file", post(api::load_audio_file))
        .route("/load-url", post(netstream::load_url_route))
        .route("/queue", post(queue::add))
        .route("/queue/play", post(queue::play))
        .with_state(AppState::new(OutputKind::Null))
}

async fn call(app: &Router, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder().uri(uri);
    let req = match body {
        Some(b) => req
            .method("POST")
            .header("content-type", "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    };
    let resp = app.clone().oneshot(req.unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn now(app: &Router) -> Value {
    call(app, "/now-playing", None).await.1
}

/// A server on localhost with `routes`.
async fn serve(routes: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
    base
}

#[tokio::test(flavor = "multi_thread")]
async fn a_files_tags_and_cover() {
    let app = app();
    let nothing = json!({
        "kind": null, "title": null, "artist": null, "album": null, "artwork": null,
    });
    assert_eq!(now(&app).await, nothing);
    let (status, _) = call(&app, "/api/v1/now-playing/artwork", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let file = json!({ "file_path": fixture("cover.flac") });
    assert_eq!(call(&app, "/load-file", Some(file)).await.0, 200);
    let playing = now(&app).await;
    assert_eq!(playing["kind"], "file");
    assert_eq!(playing["title"], "Low Water");
    assert_eq!(playing["artist"], "The Lowlands");
    assert_eq!(playing["album"], "Tidal Lines");
    assert_eq!(playing["artwork"]["content_type"], "image/png");
    let url = playing["artwork"]["url"].as_str().unwrap().to_string();

    let req = Request::builder().uri(&url).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let header = |name| resp.headers()[name].to_str().unwrap().to_string();
    assert_eq!(header(header::CONTENT_TYPE), "image/png");
    assert_eq!(header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
    assert!(header(header::CONTENT_SECURITY_POLICY).contains("sandbox"));
    assert!(header(header::CACHE_CONTROL).contains("immutable"));
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(&bytes[..], PNG);

    // The next file has neither tags nor a cover: its name will do, and the
    // old address no longer gives a picture.
    let file = json!({ "file_path": fixture("tone-5.1.opus") });
    assert_eq!(call(&app, "/load-file", Some(file)).await.0, 200);
    let playing = now(&app).await;
    assert_eq!(playing["title"], "tone-5.1");
    assert_eq!(playing["artist"], Value::Null);
    assert_eq!(playing["artwork"], Value::Null);
    assert_eq!(call(&app, &url, None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_name_it_was_queued_under_comes_first() {
    let app = app();
    let item = json!({ "file": fixture("cover.mp3"), "title": "Our song" });
    assert_eq!(call(&app, "/queue", Some(item)).await.0, 201);
    assert_eq!(call(&app, "/queue/play", Some(json!({}))).await.0, 200);
    let playing = now(&app).await;
    assert_eq!(playing["title"], "Our song");
    assert_eq!(playing["artist"], "The Lowlands");
    assert!(playing["artwork"].is_object());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stations_titles() {
    // One title in the first block, and nothing after it.
    let station = get(|| async {
        let mp3 = std::fs::read(fixture("tone.mp3")).unwrap();
        let mut title = b"StreamTitle='The Band - Song';".to_vec();
        title.resize(32, 0);
        let mut body = Vec::new();
        for (i, audio) in mp3.repeat(8).chunks(1000).enumerate() {
            body.extend_from_slice(audio);
            if audio.len() == 1000 {
                body.push(if i == 0 { 2 } else { 0 });
                if i == 0 {
                    body.extend_from_slice(&title);
                }
            }
        }
        let headers = [
            ("content-type", "audio/mpeg"),
            ("icy-metaint", "1000"),
            ("icy-name", "Radio One"),
        ];
        (headers, body)
    });
    let base = serve(Router::new().route("/live", station)).await;
    let app = app();
    let url = json!({ "url": format!("{base}/live"), "buffer_ms": 200 });
    assert_eq!(call(&app, "/load-url", Some(url)).await.0, 200);
    let deadline = Instant::now() + Duration::from_secs(5);
    while now(&app).await["title"] != "Song" {
        assert!(Instant::now() < deadline, "{}", now(&app).await);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let playing = now(&app).await;
    assert_eq!(playing["kind"], "stream");
    assert_eq!(playing["artist"], "The Band");
}

#[tokio::test(flavor = "multi_thread")]
async fn covers_are_fetched_with_care() {
    let large = || async { vec![0u8; MAX_BYTES + 1] };
    // No length given: the size only shows as it comes.
    let endless = || async {
        let chunk = Ok::<_, std::io::Error>(vec![0u8; 1 << 20]);
        Body::from_stream(futures_util::stream::iter((0..64).map(move |_| {
            chunk
                .as_ref()
                .map(Vec::clone)
                .map_err(|_| std::io::ErrorKind::Other.into())
                as std::io::Result<Vec<u8>>
        })))
    };
    let base = serve(
        Router::new()
            .route("/cover", get(|| async { PNG }))
            .route("/large", get(large))
            .route("/endless", get(endless))
            .route("/page", get(|| async { "<html>" }))
            .route("/away", get(|| async { Redirect::to("/cover") })),
    )
    .await;
    let audio = "http://192.168.1.50/1.mp3";
    let here = "127.0.0.1".parse().unwrap();
    let get = |path: &str| {
        let url = format!("{base}{path}");
        async move { fetch_cover(&url, here, audio).await }
    };
    assert_eq!(get("/cover").await.unwrap().data(), PNG);
    for bad in ["/large", "/endless", "/page", "/away", "/missing"] {
        assert!(get(bad).await.is_err(), "{bad}");
    }
    // Another device has no say over what this computer asks itself or its
    // neighbours, by number or by name.
    let phone = "192.168.1.9".parse().unwrap();
    let port = base.rsplit(':').next().unwrap();
    for host in ["127.0.0.1", "localhost", "[::1]", "192.168.1.1", "10.0.0.1"] {
        let e = fetch_cover(&format!("http://{host}:{port}/cover"), phone, audio)
            .await
            .unwrap_err();
        assert!(!e.contains("too long"), "{host}: {e}");
    }
    assert!(fetch_cover("file:///etc/passwd", here, audio)
        .await
        .is_err());
}
