// SPDX-License-Identifier: Apache-2.0

//! Search, artists and albums through the REST API: what is found plays,
//! goes into the queue and into a playlist like a folder; files that come, go
//! or change are noticed; and a restart doesn't read everything again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{delete, get, post};
use axum::Router;
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{library, queue, saved_playlists, AppState, OutputKind};

/// A daemon with its setup file in `dir`.
async fn daemon(dir: &Path) -> Router {
    let store = ConfigStore::new(dir.join("daemon.toml"));
    let state = AppState::with_config(OutputKind::Null, store);
    state.restore().await;
    Router::new()
        .route("/api/v1/library", get(library::list))
        .route("/api/v1/library/search", get(library::search))
        .route("/api/v1/library/artists", get(library::artists))
        .route("/api/v1/library/albums", get(library::albums))
        .route("/api/v1/library/queue", post(library::queue_path))
        .route("/api/v1/library/upload", post(library::upload))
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
        .with_state(state)
}

async fn send(app: &Router, method: &str, uri: &str, body: Body) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/v1{uri}"))
        .header("content-type", "application/json")
        .body(body)
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn read(app: &Router, uri: &str) -> Value {
    let (code, body) = send(app, "GET", uri, Body::empty()).await;
    assert_eq!(code, StatusCode::OK, "{uri}: {body}");
    body
}

async fn write(app: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
    send(app, "POST", uri, Body::from(body.to_string())).await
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

/// Once the files have been looked at.
async fn settled(app: &Router) -> Value {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        let s = read(app, "/library/folders").await;
        if s["index"]["scanning"] == false {
            return s;
        }
        assert!(Instant::now() < until, "{s}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn search(app: &Router, words: &str) -> Value {
    read(app, &format!("/library/search?q={}", encode(words))).await
}

fn list<'a>(answer: &'a Value, kind: &str, key: &str) -> Vec<&'a str> {
    let rows = answer[kind].as_array().unwrap();
    rows.iter().map(|v| v[key].as_str().unwrap()).collect()
}

/// A short FLAC file with the tags `title, artist, album, album artist, disc,
/// number`; empty ones are left out.
fn flac(tags: [&str; 6]) -> Vec<u8> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/tagged.flac");
    let old = std::fs::read(fixture).unwrap();
    let mut comments = Vec::new();
    let mut put = |text: &str| {
        comments.extend((text.len() as u32).to_le_bytes());
        comments.extend(text.as_bytes());
    };
    let names = [
        "TITLE",
        "ARTIST",
        "ALBUM",
        "ALBUMARTIST",
        "DISCNUMBER",
        "TRACKNUMBER",
    ];
    let given: Vec<String> = names
        .iter()
        .zip(tags)
        .filter(|(_, tag)| !tag.is_empty())
        .map(|(name, tag)| format!("{name}={tag}"))
        .collect();
    put("test");
    let mut block = comments.clone();
    comments.clear();
    block.extend((given.len() as u32).to_le_bytes());
    for tag in &given {
        block.extend((tag.len() as u32).to_le_bytes());
        block.extend(tag.as_bytes());
    }
    // `fLaC`, the blocks with their headers, then the sound.
    let mut new = old[..4].to_vec();
    let mut at = 4;
    loop {
        let (kind, last) = (old[at] & 0x7f, old[at] & 0x80 != 0);
        let len = u32::from_be_bytes([0, old[at + 1], old[at + 2], old[at + 3]]) as usize;
        let data = match kind {
            4 => &block[..],
            _ => &old[at + 4..at + 4 + len],
        };
        new.push(old[at]);
        new.extend(&(data.len() as u32).to_be_bytes()[1..]);
        new.extend(data);
        at += 4 + len;
        if last {
            break;
        }
    }
    new.extend(&old[at..]);
    new
}

fn put(music: &Path, path: &str, tags: [&str; 6]) -> PathBuf {
    let file = music.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, flac(tags)).unwrap();
    file
}

/// Two albums by one artist, a collection, and a song without tags.
fn fill(music: &Path) {
    for (path, tags) in [
        (
            "Nest/2.flac",
            ["Söng of Water", "The Ants", "Nest", "", "", "1"],
        ),
        (
            "Nest/1.flac",
            ["Leaves", "The Ants feat. Bee", "Nest", "", "", "2"],
        ),
        (
            "Hill/1.flac",
            ["Up", "The Ants", "Hill", "The Ants", "1", "1"],
        ),
        (
            "Hits/1.flac",
            ["Honey", "Bee", "Hits", "Various Artists", "", "1"],
        ),
        (
            "Hits/2.flac",
            ["Crumbs", "The Ants", "Hits", "Various Artists", "", "2"],
        ),
        ("old tapes/live.flac", ["", "", "", "", "", ""]),
    ] {
        put(music, path, tags);
    }
}

async fn with_music(dir: &Path) -> (Router, PathBuf) {
    let music = dir.join("music");
    fill(&music);
    let app = daemon(dir).await;
    let (code, body) = write(&app, "/library/folders", json!({ "path": music })).await;
    assert_eq!(code, StatusCode::CREATED, "{body}");
    settled(&app).await;
    (app, music)
}

#[tokio::test(flavor = "multi_thread")]
async fn test_search_finds_tracks_albums_and_artists() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = with_music(dir.path()).await;

    let found = search(&app, "song wat").await;
    assert_eq!(list(&found, "tracks", "title"), ["Söng of Water"]);
    assert_eq!(list(&found, "tracks", "path"), ["music/Nest/2.flac"]);
    assert_eq!(found["tracks"][0]["status"], "ready");

    let found = search(&app, "ANTS").await;
    assert_eq!(
        list(&found, "artists", "name"),
        ["The Ants", "The Ants feat. Bee"]
    );
    assert_eq!(list(&found, "albums", "name"), ["Hill", "Nest"]);
    assert_eq!(found["totals"]["tracks"], 4);
    assert_eq!(
        found["index"],
        json!({ "scanning": false, "tracks": 6 }),
        "{found}"
    );
    // Without tags, by its folder.
    let found = search(&app, "tapes").await;
    assert_eq!(list(&found, "tracks", "title"), ["live"]);

    let few = read(&app, "/library/search?q=ants&limit=1").await;
    assert_eq!(list(&few, "tracks", "title").len(), 1);
    assert_eq!(few["totals"]["tracks"], 4);
    let none = search(&app, "  ").await;
    assert_eq!(
        none["totals"],
        json!({ "artists": 0, "albums": 0, "tracks": 0 })
    );
    for bad in ["".into(), format!("?q={}", "x".repeat(201))] {
        let uri = format!("/library/search{bad}");
        let (code, _) = send(&app, "GET", &uri, Body::empty()).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{bad}");
    }
    // Where the music is on the computer isn't in an answer.
    let place = dir.path().file_name().unwrap().to_str().unwrap();
    assert!(!search(&app, "ants").await.to_string().contains(place));
}

#[tokio::test(flavor = "multi_thread")]
async fn test_albums_and_artists_play_queue_and_save_like_folders() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = with_music(dir.path()).await;

    let artists = read(&app, "/library/artists").await;
    assert_eq!(
        list(&artists, "artists", "name"),
        ["The Ants", "Bee", "Various Artists"]
    );
    assert_eq!(artists["artists"][0]["album_count"], 2);
    assert_eq!(artists["artists"][0]["track_count"], 4);
    let albums = read(&app, "/library/albums?limit=2").await;
    assert_eq!(list(&albums, "albums", "name"), ["Hill", "Hits"]);
    assert_eq!(albums["total"], 3);

    // An artist lists albums and the songs on others' albums.
    let ants = artists["artists"][0]["path"].as_str().unwrap();
    let listing = read(&app, &format!("/library?path={}", encode(ants))).await;
    assert_eq!(listing["name"], "The Ants");
    assert_eq!(listing["parent"], "");
    assert_eq!(list(&listing, "albums", "name"), ["Hill", "Nest"]);
    assert_eq!(list(&listing, "tracks", "title"), ["Crumbs"]);
    let nest = listing["albums"][1]["path"].as_str().unwrap();
    assert_eq!(listing["albums"][1]["artist"], "The Ants");
    let album = read(&app, &format!("/library?path={}", encode(nest))).await;
    assert_eq!(list(&album, "tracks", "name"), ["2.flac", "1.flac"]);

    let titles = |items: &Value| -> Vec<String> {
        let items = items.as_array().unwrap().iter();
        items.map(|i| i["title"].as_str().unwrap().into()).collect()
    };
    let (code, queued) = write(
        &app,
        "/library/queue",
        json!({ "path": ants, "play": true }),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{queued}");
    assert_eq!(
        titles(&queued["items"]),
        ["Up", "Söng of Water", "Leaves", "Crumbs"]
    );
    assert_eq!(queued["items"][0]["library"], "music/Hill/1.flac");
    assert_eq!(queued["queue"]["current_index"], 0);

    write(
        &app,
        "/playlists",
        json!({ "name": "Evening", "empty": true }),
    )
    .await;
    let (code, added) = write(&app, "/playlists/evening/items", json!({ "library": nest })).await;
    assert_eq!(code, StatusCode::CREATED, "{added}");
    assert_eq!(titles(&added["items"]), ["Söng of Water", "Leaves"]);

    for gone in ["album:0123456789abcdef", "artist:x", "album:../../x"] {
        let (code, _) = write(&app, "/library/queue", json!({ "path": gone })).await;
        assert!(code.is_client_error(), "{gone}");
        let uri = format!("/library?path={}", encode(gone));
        let (code, _) = send(&app, "GET", &uri, Body::empty()).await;
        assert!(code.is_client_error(), "{gone}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_files_that_come_go_or_change_are_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let (app, music) = with_music(dir.path()).await;
    let tracks = |words: &'static str| {
        let app = app.clone();
        async move { search(&app, words).await["totals"]["tracks"].clone() }
    };

    // New, renamed, deleted and with other tags.
    put(&music, "New/1.flac", ["Dust", "Cat", "New", "", "", "1"]);
    std::fs::remove_file(music.join("Hill/1.flac")).unwrap();
    std::fs::rename(music.join("Nest"), music.join("Nest 2")).unwrap();
    put(
        &music,
        "Hits/1.flac",
        ["Nectar and more", "Bee", "Hits", "Various Artists", "", "1"],
    );
    write(&app, "/library/rescan", json!({})).await;
    settled(&app).await;
    assert_eq!(tracks("dust").await, 1);
    assert_eq!(tracks("up").await, 0);
    assert_eq!(tracks("honey").await, 0);
    assert_eq!(tracks("nectar").await, 1);
    let moved = search(&app, "leaves").await;
    assert_eq!(list(&moved, "tracks", "path"), ["music/Nest 2/1.flac"]);
    assert_eq!(
        list(&search(&app, "nest").await, "albums", "name"),
        ["Nest"]
    );

    // Opening a folder is enough for the files in it.
    put(&music, "New/2.flac", ["Fur", "Cat", "New", "", "", "2"]);
    read(&app, "/library?path=music/New").await;
    assert_eq!(tracks("fur").await, 1);

    // An upload is there at once, and gone at once.
    let body = Body::from(flac(["Sent", "Phone", "", "", "", ""]));
    let (code, _) = send(&app, "POST", "/library/upload?name=sent.flac", body).await;
    assert_eq!(code, StatusCode::CREATED);
    let sent = search(&app, "phone").await;
    assert_eq!(list(&sent, "tracks", "path"), ["uploads/sent.flac"]);
    send(&app, "DELETE", "/library/uploads/sent.flac", Body::empty()).await;
    assert_eq!(tracks("phone").await, 0);

    // A folder that is taken out isn't searched any more.
    send(&app, "DELETE", "/library/folders/music", Body::empty()).await;
    assert_eq!(tracks("dust").await, 0);
    let none = read(&app, "/library/artists").await;
    assert_eq!(none["total"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_drive_that_is_away_is_not_searched_and_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let (app, music) = with_music(dir.path()).await;
    let away = dir.path().join("away");
    let found = |app: &Router| {
        let app = app.clone();
        async move { search(&app, "ants").await["totals"]["tracks"].clone() }
    };
    // Unplugged, with and without the empty folder that it belongs on.
    for empty in [false, true] {
        std::fs::rename(&music, &away).unwrap();
        if empty {
            std::fs::create_dir(&music).unwrap();
        }
        assert_eq!(found(&app).await, 0, "{empty}");
        write(&app, "/library/rescan", json!({})).await;
        settled(&app).await;
        assert_eq!(found(&app).await, 0, "{empty}");
        // Also for a daemon that starts while it is away.
        let later = daemon(dir.path()).await;
        settled(&later).await;
        assert_eq!(found(&later).await, 0, "{empty}");
        if empty {
            std::fs::remove_dir(&music).unwrap();
        }
        std::fs::rename(&away, &music).unwrap();
        // At once: what was known of its files was kept.
        assert_eq!(found(&app).await, 4, "{empty}");
        assert_eq!(found(&later).await, 4, "{empty}");
        settled(&app).await;
        settled(&later).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_restart_does_not_read_unchanged_files_again() {
    let dir = tempfile::tempdir().unwrap();
    let (app, music) = with_music(dir.path()).await;
    drop(app);
    let saved = dir.path().join("library-index.jsonl");
    assert!(saved.is_file());

    // The same size and time, but not audio any more: only who reads it knows.
    let file = music.join("Nest/2.flac");
    let meta = std::fs::metadata(&file).unwrap();
    std::fs::write(&file, vec![0; meta.len() as usize]).unwrap();
    let open = std::fs::File::options().write(true).open(&file).unwrap();
    open.set_modified(meta.modified().unwrap()).unwrap();
    drop(open);
    // And one that came while the daemon was off.
    put(&music, "New/1.flac", ["Dust", "Cat", "New", "", "", "1"]);

    let app = daemon(dir.path()).await;
    let s = settled(&app).await;
    assert_eq!(s["index"]["tracks"], 7, "{s}");
    assert_eq!(search(&app, "water").await["totals"]["tracks"], 1);
    assert_eq!(search(&app, "dust").await["totals"]["tracks"], 1);

    // A damaged file is no loss: then they are read again.
    std::fs::write(&saved, "{").unwrap();
    let app = daemon(dir.path()).await;
    let s = settled(&app).await;
    assert_eq!(s["index"]["tracks"], 6, "{s}");
    assert_eq!(search(&app, "water").await["totals"]["tracks"], 0);
}

/// How long a large library takes. Not part of the checks: it makes as many
/// files as `LIBRARY_FILES` says (20,000), and prints what it measures.
///
/// ```bash
/// cargo test --release -p audio-ninja-daemon --test library_search_tests -- --ignored --nocapture
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "makes thousands of files and takes minutes"]
async fn a_large_library() {
    const WORDS: [&str; 24] = [
        "amber", "harbour", "winter", "copper", "meadow", "signal", "paper", "river", "glass",
        "north", "velvet", "engine", "summer", "hollow", "marble", "orchid", "thunder", "silver",
        "lantern", "garden", "distant", "echo", "granite", "wander",
    ];
    let files: usize = std::env::var("LIBRARY_FILES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(20_000);
    let words = |seed: usize| {
        let (a, b, c) = (seed % 24, seed / 24 % 24, seed / 576 % 24);
        format!("{} {} {}", WORDS[a], WORDS[b], WORDS[c])
    };
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    for i in 0..files {
        // 10 songs to an album, 4 albums to an artist.
        let (album, artist) = (i / 10, i / 40);
        let name = format!("{} {artist}", words(artist * 7 + 3));
        let record = format!("{} {album}", words(album * 5 + 1));
        let title = words(i * 11 + 5);
        let number = (i % 10 + 1).to_string();
        let path = format!("{name}/{record}/{number:0>2} {title}.flac");
        put(&music, &path, [&title, &name, &record, &name, "1", &number]);
    }
    let app = daemon(dir.path()).await;
    let start = Instant::now();
    write(&app, "/library/folders", json!({ "path": music })).await;
    let wait = |app: Router| async move {
        while read(&app, "/library/folders").await["index"]["scanning"] == true {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    wait(app.clone()).await;
    println!("{files} files read in {:.1?}", start.elapsed());
    let first = Instant::now();
    search(&app, "amber").await;
    println!("first search {:.1?}", first.elapsed());
    for words in ["amber", "a", "winter copper", "nothing such"] {
        let start = Instant::now();
        let found = search(&app, words).await;
        let took = start.elapsed();
        println!("{words:?}: {} in {took:.1?}", found["totals"]);
    }
    for kind in ["artists", "albums"] {
        let start = Instant::now();
        let all = read(&app, &format!("/library/{kind}")).await;
        println!("{} {kind} in {:.1?}", all["total"], start.elapsed());
    }
    let saved = std::fs::metadata(dir.path().join("library-index.jsonl")).unwrap();
    println!("saved in {} kB", saved.len() / 1000);

    drop(app);
    let start = Instant::now();
    let app = daemon(dir.path()).await;
    while search(&app, "amber").await["totals"]["tracks"] == 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    println!("after a restart, found in {:.1?}", start.elapsed());
    wait(app.clone()).await;
    println!("after a restart, all looked at in {:.1?}", start.elapsed());
}
