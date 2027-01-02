// SPDX-License-Identifier: Apache-2.0

//! The music library and uploads through the REST API, on the null output:
//! browsing with tags, staying inside the chosen folders, refusing what is
//! not a playable file, and playing an uploaded file to its end.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
use axum::routing::{delete, get, post};
use axum::Router;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tower::util::ServiceExt;

use audio_ninja_daemon::auth::{self, ApiAuth};
use audio_ninja_daemon::origin_guard::AllowedOrigins;
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, library, queue, saved_playlists, AppState, OutputKind};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../core/tests/fixtures")
        .join(name)
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/library", get(library::list))
        .route("/api/v1/library/queue", post(library::queue_path))
        .route("/api/v1/library/upload", post(library::upload))
        .route("/api/v1/library/uploads", post(library::set_uploads))
        .route(
            "/api/v1/library/uploads/{name}",
            delete(library::delete_upload),
        )
        .route(
            "/api/v1/library/folders",
            get(library::get_settings).post(library::add_folder),
        )
        .route(
            "/api/v1/library/folders/{id}",
            delete(library::remove_folder),
        )
        .route("/api/v1/library/rescan", post(library::rescan))
        .merge(saved_playlists::routes())
        .route("/api/v1/queue", get(queue::get_queue).delete(queue::clear))
        .route("/api/v1/queue/play", post(queue::play))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .with_state(state)
}

/// A daemon with its setup file in `dir`, so uploads go to `dir/uploads`.
async fn daemon(dir: &Path) -> Router {
    let store = ConfigStore::new(dir.join("daemon.toml"));
    let state = AppState::with_config(OutputKind::Null, store);
    state.restore().await;
    router(state)
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(v) => req
            .header("content-type", "application/json")
            .body(Body::from(v.to_string())),
        None => req.body(Body::empty()),
    };
    call(app, req.unwrap()).await
}

/// Percent-encode everything that is not a letter or digit.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn browse(app: &Router, path: &str) -> (StatusCode, Value) {
    let uri = format!("/api/v1/library?path={}", encode(path));
    send(app, "GET", &uri, None).await
}

fn upload_request(name: &str, body: Body) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!("/api/v1/library/upload?name={}", encode(name)))
        .body(body)
        .unwrap()
}

async fn upload(app: &Router, name: &str, body: impl Into<Body>) -> (StatusCode, Value) {
    call(app, upload_request(name, body.into())).await
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect()
}

/// Everything in the uploads folder but its marker, partial files included.
fn uploaded(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir.join("uploads"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .filter(|n| n != ".audio-ninja-uploads")
        .collect();
    found.sort();
    found
}

/// `music/Tidal Lines/{2 two.flac,10 ten.mp3,cd 2/last.ogg}`, `music/broken.flac`,
/// and files that must not show.
fn music(dir: &Path) -> PathBuf {
    let music = dir.join("music");
    let album = music.join("Tidal Lines");
    std::fs::create_dir_all(album.join("cd 2")).unwrap();
    std::fs::create_dir_all(music.join(".hidden")).unwrap();
    std::fs::copy(fixture("tagged.flac"), album.join("2 two.flac")).unwrap();
    std::fs::copy(fixture("tagged.mp3"), album.join("10 ten.mp3")).unwrap();
    std::fs::copy(fixture("tone.ogg"), album.join("cd 2/last.ogg")).unwrap();
    std::fs::copy(fixture("tone.ogg"), music.join(".hidden/x.ogg")).unwrap();
    std::fs::write(album.join("cover.jpg"), b"x").unwrap();
    std::fs::write(music.join("broken.flac"), b"not audio").unwrap();
    std::fs::write(dir.join("secret.flac"), b"x").unwrap();
    music
}

async fn add_music(app: &Router, music: &Path) {
    let (code, body) = send(
        app,
        "POST",
        "/api/v1/library/folders",
        Some(json!({ "path": music })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{body}");
    assert_eq!(body["id"], "music");
}

#[tokio::test(flavor = "multi_thread")]
async fn test_browse_shows_folders_and_tagged_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    add_music(&app, &music(dir.path())).await;

    let (code, top) = browse(&app, "").await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(names(&top["folders"]), ["music", "Uploads"]);
    assert_eq!(top["parent"], Value::Null);

    let (_, music) = browse(&app, "music").await;
    assert_eq!(names(&music["folders"]), ["Tidal Lines"]);
    assert_eq!(music["parent"], "");
    assert_eq!(names(&music["tracks"]), ["broken.flac"]);
    assert_eq!(music["tracks"][0]["status"], "unreadable");

    let path = music["folders"][0]["path"].as_str().unwrap();
    let (_, album) = browse(&app, path).await;
    assert_eq!(album["name"], "Tidal Lines");
    assert_eq!(album["parent"], "music");
    assert_eq!(names(&album["folders"]), ["cd 2"]);
    assert_eq!(names(&album["tracks"]), ["2 two.flac", "10 ten.mp3"]);
    let t = &album["tracks"][0];
    assert_eq!(t["status"], "ready");
    assert_eq!(t["path"], "music/Tidal Lines/2 two.flac");
    assert_eq!(t["title"], "Low Water");
    assert_eq!(t["artist"], "The Lowlands");
    assert_eq!(t["album"], "Tidal Lines");
    assert_eq!(t["track_number"], 7);
    assert_eq!(t["channels"], 2);
    assert_eq!(t["layout"], "stereo");
    assert!((t["duration_secs"].as_f64().unwrap() - 0.3).abs() < 0.05);
    // Where the folder is on the computer is not in a listing.
    assert!(!album
        .to_string()
        .contains(dir.path().file_name().unwrap().to_str().unwrap()));

    // No tags: the file's name.
    let (_, cd2) = browse(&app, "music/Tidal Lines/cd 2").await;
    assert_eq!(cd2["tracks"][0]["title"], "last");

    // The background scan gets to all of them.
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let (_, s) = send(&app, "GET", "/api/v1/library/folders", None).await;
        if s["index"]["scanning"] == false && s["index"]["tracks"] == 3 {
            break;
        }
        assert!(Instant::now() < until, "{s}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_paths_cannot_leave_the_folders() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    let music = music(dir.path());
    add_music(&app, &music).await;
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(dir.path(), music.join("up")).unwrap();
        symlink(dir.path().join("secret.flac"), music.join("secret.flac")).unwrap();
        symlink("/etc", music.join("etc")).unwrap();
    }

    let absolute = dir.path().join("secret.flac");
    for (path, code) in [
        ("..", 400),
        ("music/..", 400),
        ("music/../secret.flac", 400),
        ("music/Tidal Lines/../../secret.flac", 400),
        ("music/%2e%2e/secret.flac", 404),
        ("music\\..\\secret.flac", 400),
        ("music/..\\secret.flac", 400),
        ("/etc", 400),
        ("music//etc", 400),
        ("music/.hidden", 400),
        ("music/.hidden/x.ogg", 400),
        ("music/\0", 400),
        ("music/up", 404),
        ("music/up/secret.flac", 404),
        ("music/secret.flac", 404),
        ("music/etc", 404),
        ("music/missing", 404),
        ("other", 404),
        ("uploads/../secret.flac", 400),
        (absolute.to_str().unwrap(), 400),
    ] {
        let (got, body) = browse(&app, path).await;
        assert_eq!(got.as_u16(), code, "browse {path:?}: {body}");
        let (got, body) = send(
            &app,
            "POST",
            "/api/v1/library/queue",
            Some(json!({ "path": path })),
        )
        .await;
        assert_eq!(got.as_u16(), code, "queue {path:?}: {body}");
        let (got, _) = send(
            &app,
            "DELETE",
            &format!("/api/v1/library/uploads/{}", encode(path)),
            None,
        )
        .await;
        assert!(got.is_client_error(), "delete {path:?}: {got}");
    }
    assert!(dir.path().join("secret.flac").exists());

    // Links that lead out don't show, and queueing the folder skips them.
    let (_, list) = browse(&app, "music").await;
    assert_eq!(names(&list["folders"]), ["Tidal Lines"]);
    assert_eq!(names(&list["tracks"]), ["broken.flac"]);
    let (_, queued) = send(
        &app,
        "POST",
        "/api/v1/library/queue",
        Some(json!({ "path": "music" })),
    )
    .await;
    assert_eq!(queued["items"].as_array().unwrap().len(), 3, "{queued}");
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_queued_track_is_checked_again_when_it_plays() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    add_music(&app, &music(dir.path())).await;
    let track = "music/Tidal Lines/2 two.flac";
    let queue_it = json!({ "path": track, "play": true });
    let (code, body) = send(&app, "POST", "/api/v1/library/queue", Some(queue_it)).await;
    assert_eq!(code, StatusCode::CREATED, "{body}");
    assert_eq!(body["items"][0]["library"], track);
    assert_eq!(body["items"][0]["title"], "Low Water");
    assert_eq!(body["queue"]["current_index"], 0);

    // Out of the library: the item stays but does not play.
    let (code, _) = send(&app, "DELETE", "/api/v1/library/folders/music", None).await;
    assert_eq!(code, StatusCode::NO_CONTENT);
    let (code, body) = send(&app, "POST", "/api/v1/queue/play", None).await;
    assert_eq!(code, StatusCode::BAD_GATEWAY, "{body}");
    assert!(body["error"]
        .as_str()
        .unwrap()
        .contains("not in the library"));
    assert!(dir.path().join("music/Tidal Lines/2 two.flac").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn test_folders_are_checked_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    let music = music(dir.path());
    add_music(&app, &music).await;

    let root = music.ancestors().last().unwrap().to_path_buf();
    let add = |path: PathBuf| {
        let app = app.clone();
        async move {
            let body = json!({ "path": path });
            send(&app, "POST", "/api/v1/library/folders", Some(body)).await
        }
    };
    for (path, code) in [
        (PathBuf::from("music"), 400),
        (PathBuf::from(""), 400),
        (root, 400),
        (dir.path().join("missing"), 400),
        (dir.path().join("secret.flac"), 400),
        (music.clone(), 409),
        (music.join("Tidal Lines"), 409),
        (dir.path().to_path_buf(), 409),
        (music.join("../music"), 409),
    ] {
        let (got, body) = add(path.clone()).await;
        assert_eq!(got.as_u16(), code, "{path:?}: {body}");
    }
    // A second folder with the same name gets its own id.
    std::fs::create_dir_all(dir.path().join("b/music")).unwrap();
    let (_, second) = add(dir.path().join("b/music")).await;
    assert_eq!(second["id"], "music-2");

    // After a restart they are there, and a missing one is said to be.
    std::fs::remove_dir_all(dir.path().join("b/music")).unwrap();
    let app = daemon(dir.path()).await;
    let (_, s) = send(&app, "GET", "/api/v1/library/folders", None).await;
    assert_eq!(s["folders"][0]["id"], "music");
    assert_eq!(s["folders"][0]["available"], true);
    assert_eq!(s["folders"][1]["id"], "music-2");
    assert_eq!(s["folders"][1]["available"], false);
    assert_eq!(browse(&app, "music").await.0, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_an_uploaded_file_plays_to_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    let audio = std::fs::read(fixture("tagged.flac")).unwrap();

    // In small pieces and without a length, as a browser may send it.
    let pieces: Vec<Result<Bytes, std::io::Error>> = audio
        .chunks(1000)
        .map(|c| Ok(Bytes::copy_from_slice(c)))
        .collect();
    let body = Body::from_stream(futures_util::stream::iter(pieces));
    let (code, body) = upload(&app, "Low Water?.FLAC", body).await;
    assert_eq!(code, StatusCode::CREATED, "{body}");
    assert_eq!(body["track"]["path"], "uploads/Low Water_.flac");
    assert_eq!(body["track"]["title"], "Low Water");
    let stored = dir.path().join("uploads/Low Water_.flac");
    assert_eq!(std::fs::read(&stored).unwrap(), audio);

    // The same name again does not replace it.
    let (_, again) = upload(&app, "Low Water?.flac", audio.clone()).await;
    assert_eq!(again["track"]["path"], "uploads/Low Water_ (2).flac");
    let (_, list) = browse(&app, "uploads").await;
    assert_eq!(list["tracks"].as_array().unwrap().len(), 2);

    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/library/queue",
        Some(json!({ "path": "uploads/Low Water_.flac", "play": true })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED);
    // In the queue, so it cannot be deleted under the player.
    let file = "/api/v1/library/uploads/Low%20Water%5F.flac";
    let (code, _) = send(&app, "DELETE", file, None).await;
    assert_eq!(code, StatusCode::CONFLICT);

    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let (_, s) = send(&app, "GET", "/api/v1/transport/playback-status", None).await;
        if s["transport_state"] == "Stopped" && s["position"] == s["total_samples"] {
            assert!(s["total_samples"].as_u64().unwrap() > 6000, "{s}");
            break;
        }
        assert!(Instant::now() < until, "{s}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    send(&app, "DELETE", "/api/v1/queue", None).await;
    let (code, body) = send(&app, "DELETE", file, None).await;
    assert_eq!(code, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(uploaded(dir.path()), ["Low Water_ (2).flac"]);
}

/// A well-formed zip archive whose one entry unpacks to far more than its
/// size, as a zip bomb does. Only its form matters: nothing unpacks it.
fn zip_bomb() -> Vec<u8> {
    let mut zip = b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x00\x00".to_vec();
    zip.extend_from_slice(&[0; 4]);
    zip.extend_from_slice(&1000u32.to_le_bytes());
    zip.extend_from_slice(&u32::MAX.to_le_bytes());
    zip.extend_from_slice(&[8, 0, 0, 0]);
    zip.extend_from_slice(b"bomb.wav");
    zip.extend_from_slice(&[0; 1000]);
    zip
}

#[tokio::test(flavor = "multi_thread")]
async fn test_uploads_that_are_not_playable_files_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    let audio = std::fs::read(fixture("tone.mp3")).unwrap();

    for (name, code) in [
        ("../evil.mp3", 400),
        ("..\\evil.mp3", 400),
        ("/tmp/evil.mp3", 400),
        ("a/b.mp3", 400),
        (".evil.mp3", 400),
        ("evil\0.mp3", 400),
        ("", 400),
        ("evil.sh", 415),
        ("bomb.zip", 415),
        ("song.mp3.gz", 415),
        ("evil", 415),
    ] {
        let (got, body) = upload(&app, name, audio.clone()).await;
        assert_eq!(got.as_u16(), code, "{name:?}: {body}");
    }

    // The right name, but not audio inside.
    for (name, data) in [
        ("bomb.flac", zip_bomb()),
        ("bomb.wav", zip_bomb()),
        ("bomb.iamf", zip_bomb()),
        ("page.mp3", b"<html><script>alert(1)</script></html>".to_vec()),
        ("empty.ogg", Vec::new()),
        // A WAV header alone, claiming 4 GB of zero-channel audio.
        (
            "liar.wav",
            b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\x10\0data\xff\xff\xff\xff".to_vec(),
        ),
    ] {
        let (got, body) = upload(&app, name, data).await;
        assert_eq!(got, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{name}: {body}");
    }

    // Compressed bodies are not unpacked, and forms are not taken apart.
    for (header, value) in [
        ("content-encoding", "gzip"),
        ("content-type", "multipart/form-data; boundary=x"),
    ] {
        let mut req = upload_request("song.mp3", Body::from(audio.clone()));
        req.headers_mut().insert(header, value.parse().unwrap());
        let (got, _) = call(&app, req).await;
        assert_eq!(got, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{value}");
    }
    assert_eq!(uploaded(dir.path()), [""; 0]);
    let outside: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains("evil"))
        .collect();
    assert!(outside.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn test_uploads_stop_at_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    let set = |body: Value| {
        let app = app.clone();
        async move { send(&app, "POST", "/api/v1/library/uploads", Some(body)).await }
    };
    let (code, s) = set(json!({ "max_file_mb": 1, "max_total_mb": 2 })).await;
    assert_eq!(code, StatusCode::OK, "{s}");
    assert_eq!(s["uploads"]["max_file_mb"], 1);
    assert_eq!(s["uploads"]["keep_days"], 30, "left as it was");
    assert_eq!(set(json!({ "max_file_mb": 3 })).await.0, 400);

    // A length over the limit is refused before the body is read.
    let never = futures_util::stream::pending::<Result<Bytes, std::io::Error>>();
    let mut req = upload_request("big.wav", Body::from_stream(never));
    req.headers_mut()
        .insert("content-length", (1024 * 1024 + 1).into());
    let got = tokio::time::timeout(Duration::from_secs(5), call(&app, req)).await;
    assert_eq!(got.unwrap().0, StatusCode::PAYLOAD_TOO_LARGE);

    // Without a length, an endless body is cut off at the limit.
    let endless = futures_util::stream::repeat_with(|| {
        Ok::<_, std::io::Error>(Bytes::from_static(&[0; 65536]))
    });
    let got = tokio::time::timeout(
        Duration::from_secs(20),
        upload(&app, "endless.wav", Body::from_stream(endless)),
    );
    assert_eq!(got.await.unwrap().0, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(uploaded(dir.path()), [""; 0]);

    // The oldest make room for a new one, but not one in the queue or in a
    // playlist.
    let mut wav = Vec::new();
    {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::new(std::io::Cursor::new(&mut wav), spec).unwrap();
        for _ in 0..450_000 {
            w.write_sample(0i16).unwrap();
        }
        w.finalize().unwrap();
    }
    for name in ["one.wav", "two.wav"] {
        assert_eq!(upload(&app, name, wav.clone()).await.0, StatusCode::CREATED);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let one = json!({ "path": "uploads/one.wav" });
    let (code, _) = send(&app, "POST", "/api/v1/library/queue", Some(one)).await;
    assert_eq!(code, StatusCode::CREATED);
    assert_eq!(
        upload(&app, "three.wav", wav.clone()).await.0,
        StatusCode::CREATED
    );
    assert_eq!(uploaded(dir.path()), ["one.wav", "three.wav"]);
    let evening = json!({ "name": "Evening", "empty": true });
    let (code, _) = send(&app, "POST", "/api/v1/playlists", Some(evening)).await;
    assert_eq!(code, StatusCode::CREATED);
    let three = json!({ "library": "uploads/three.wav" });
    let to = "/api/v1/playlists/evening/items";
    let (code, added) = send(&app, "POST", to, Some(three)).await;
    assert_eq!(code, StatusCode::CREATED, "{added}");
    assert_eq!(added["items"][0]["title"], "three");
    let (code, body) = send(&app, "DELETE", "/api/v1/library/uploads/three.wav", None).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert!(
        body["error"].as_str().unwrap().contains("Evening"),
        "{body}"
    );
    let (code, body) = upload(&app, "four.wav", wav).await;
    assert_eq!(code, StatusCode::INSUFFICIENT_STORAGE, "{body}");
    assert_eq!(uploaded(dir.path()), ["one.wav", "three.wav"]);

    // Off means off.
    let (_, s) = set(json!({ "enabled": false })).await;
    assert_eq!(s["uploads"]["available"], false);
    let audio = std::fs::read(fixture("tone.mp3")).unwrap();
    assert_eq!(upload(&app, "a.mp3", audio).await.0, StatusCode::FORBIDDEN);
    assert_eq!(browse(&app, "uploads").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_an_upload_that_breaks_off_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let app = daemon(dir.path()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });

    let mut sock = tokio::net::TcpStream::connect(addr).await.unwrap();
    sock.write_all(
        b"POST /api/v1/library/upload?name=a.mp3 HTTP/1.1\r\nHost: x\r\nContent-Length: 9999\r\n\r\nabc",
    )
    .await
    .unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while uploaded(dir.path()).is_empty() {
        assert!(Instant::now() < until, "the upload did not start");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    drop(sock);
    while !uploaded(dir.path()).is_empty() {
        assert!(Instant::now() < until, "{:?}", uploaded(dir.path()));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_other_devices_need_the_token_and_web_pages_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let auth = Arc::new(ApiAuth::new(Some("secret".into()), true, None));
    let origins = AllowedOrigins::new(Vec::<String>::new()).unwrap();
    // No peer address in this test, which counts as another device.
    let app = auth::secure(daemon(dir.path()).await, auth, &origins);
    let audio = std::fs::read(fixture("tone.mp3")).unwrap();

    let (code, _) = upload(&app, "a.mp3", audio.clone()).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
    assert_eq!(browse(&app, "").await.0, StatusCode::UNAUTHORIZED);
    let mut req = upload_request("a.mp3", Body::from(audio.clone()));
    req.headers_mut()
        .insert("authorization", "Bearer secret".parse().unwrap());
    req.headers_mut()
        .insert("origin", "http://evil.example".parse().unwrap());
    assert_eq!(call(&app, req).await.0, StatusCode::FORBIDDEN);
    assert_eq!(uploaded(dir.path()), [""; 0]);

    let mut req = upload_request("a.mp3", Body::from(audio));
    req.headers_mut()
        .insert("authorization", "Bearer secret".parse().unwrap());
    assert_eq!(call(&app, req).await.0, StatusCode::CREATED);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_folder_with_other_files_is_never_used_for_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let music = music(dir.path());
    std::fs::copy(fixture("tone.mp3"), music.join("mine.mp3")).unwrap();
    // A literal TOML string, as Windows paths have backslashes.
    std::fs::write(
        dir.path().join("daemon.toml"),
        format!(
            "[library.uploads]\ndir = '{}'\nkeep_days = 1\n",
            music.display()
        ),
    )
    .unwrap();
    let app = daemon(dir.path()).await;
    let audio = std::fs::read(fixture("tone.mp3")).unwrap();
    let (code, body) = upload(&app, "a.mp3", audio).await;
    assert_eq!(code, StatusCode::FORBIDDEN, "{body}");
    let mine = "/api/v1/library/uploads/mine.mp3";
    let (code, _) = send(&app, "DELETE", mine, None).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert_eq!(browse(&app, "uploads").await.0, StatusCode::NOT_FOUND);
    let (_, s) = send(&app, "GET", "/api/v1/library/folders", None).await;
    assert_eq!(s["uploads"]["available"], false);
    assert!(music.join("mine.mp3").exists());
    assert!(!music.join("a.mp3").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn test_without_a_setup_file_there_are_no_uploads() {
    let app = router(AppState::new(OutputKind::Null));
    let audio = std::fs::read(fixture("tone.mp3")).unwrap();
    let (code, body) = upload(&app, "a.mp3", audio).await;
    assert_eq!(code, StatusCode::FORBIDDEN, "{body}");
    let (_, top) = browse(&app, "").await;
    assert_eq!(top["folders"], json!([]));
}
