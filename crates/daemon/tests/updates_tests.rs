// SPDX-License-Identifier: Apache-2.0

//! Looking for a newer version, against made-up answers in place of GitHub.

use std::sync::{Arc, Mutex};

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::updates::{self, UpdateService};
use audio_ninja_daemon::{AppState, OutputKind};
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

/// Answers like GitHub, and writes down what it is asked.
#[derive(Clone)]
struct FakeGitHub {
    answer: Arc<Mutex<(StatusCode, String)>>,
    asked: Arc<Mutex<Vec<HeaderMap>>>,
    url: String,
}

impl FakeGitHub {
    async fn start(releases: Value) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fake = Self {
            answer: Arc::new(Mutex::new((StatusCode::OK, releases.to_string()))),
            asked: Arc::default(),
            url: format!("http://{}/releases", listener.local_addr().unwrap()),
        };
        let (answer, asked) = (fake.answer.clone(), fake.asked.clone());
        let app = Router::new().route(
            "/releases",
            get(move |headers: HeaderMap| async move {
                asked.lock().unwrap().push(headers);
                answer.lock().unwrap().clone()
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        fake
    }

    fn answers(&self, status: StatusCode, body: &str) {
        *self.answer.lock().unwrap() = (status, body.into());
    }

    fn times_asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

fn release(tag: &str, prerelease: bool) -> Value {
    json!({
        "tag_name": tag, "name": tag, "draft": false, "prerelease": prerelease,
        "html_url": "https://example.com/not-this-one",
        "published_at": "2027-01-05T10:00:00Z",
        "body": "Everything that changed",
        "assets": [{ "name": "checksums.txt", "size": 1 }],
    })
}

fn state(url: &str, current: &str) -> AppState {
    let mut state = AppState::new(OutputKind::Null);
    state.updates = Arc::new(UpdateService::new(url, true).at_version(current));
    state
}

async fn call(state: &AppState, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let app = Router::new()
        .route(
            "/updates",
            get(updates::get_updates).post(updates::set_updates),
        )
        .route("/updates/check", post(updates::check_updates))
        .with_state(state.clone());
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn check(state: &AppState) -> Value {
    let (status, view) = call(state, "POST", "/updates/check", None).await;
    assert_eq!(status, 200, "{view}");
    view
}

#[tokio::test]
async fn test_tells_of_a_newer_release_and_how_to_get_it() {
    let github = FakeGitHub::start(json!([release("v0.3.0", false), release("v0.2.0", false)]));
    let github = github.await;
    let state = state(&github.url, "0.2.0");

    // Nothing is asked until it is time, or somebody wants to know.
    let (_, before) = call(&state, "GET", "/updates", None).await;
    assert_eq!(before["available"], false);
    assert_eq!(before["latest"], Value::Null);
    assert_eq!(before["checked_at_ms"], Value::Null);
    assert_eq!(before["automatic"], true);
    assert_eq!(github.times_asked(), 0);

    let view = check(&state).await;
    assert_eq!(view["current"], "0.2.0");
    assert_eq!(view["available"], true);
    assert_eq!(view["latest"]["version"], "0.3.0");
    // Made here, and not taken from the answer.
    assert_eq!(
        view["latest"]["page"],
        "https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v0.3.0"
    );
    assert_eq!(view["latest"]["test_version"], false);
    assert!(view["guidance"]
        .as_str()
        .unwrap()
        .contains("Your setup stays"));
    assert!(view["checked_at_ms"].as_u64().unwrap() > 1_700_000_000_000);
    assert_eq!(view["error"], Value::Null);

    // Asking again at once doesn't trouble GitHub.
    check(&state).await;
    assert_eq!(github.times_asked(), 1);
}

#[tokio::test]
async fn test_says_nothing_about_the_user_or_the_version() {
    let github = FakeGitHub::start(json!([])).await;
    check(&state(&github.url, "0.2.0")).await;
    let asked = github.asked.lock().unwrap();
    let mut names: Vec<_> = asked[0].keys().map(|n| n.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["accept", "host", "user-agent"]);
    assert_eq!(asked[0]["user-agent"], "audio-ninja");
}

#[tokio::test]
async fn test_older_same_and_missing_releases_are_no_update() {
    let same = json!([release("v0.2.0", false)]);
    let older = json!([release("v0.1.0", false)]);
    let test_only = json!([release("v0.3.0-rc.1", true)]);
    for (releases, latest) in [
        (same, json!("0.2.0")),
        (older, json!("0.1.0")),
        (test_only, Value::Null),
        (json!([]), Value::Null),
    ] {
        let github = FakeGitHub::start(releases.clone()).await;
        let view = check(&state(&github.url, "0.2.0")).await;
        assert_eq!(view["available"], false, "{releases}");
        assert_eq!(view["latest"]["version"], latest, "{releases}");
        assert_eq!(view["guidance"], Value::Null);
        assert_eq!(view["error"], Value::Null);
        assert!(view["checked_at_ms"].is_u64());
    }
}

#[tokio::test]
async fn test_test_versions_hear_of_newer_test_versions() {
    let github = FakeGitHub::start(json!([release("v0.2.0-rc.2", true)])).await;
    let view = check(&state(&github.url, "0.2.0-rc.1")).await;
    assert_eq!(view["available"], true);
    assert_eq!(view["latest"]["test_version"], true);
}

#[tokio::test]
async fn test_a_failure_says_why_and_keeps_what_was_found() {
    let github = FakeGitHub::start(json!([release("v0.3.0", false)])).await;
    for (status, body, why) in [
        (403, "{}", "no more requests"),
        (429, "", "no more requests"),
        (404, "{}", "HTTP 404"),
        (502, "<html>", "HTTP 502"),
        (200, "<html>", "can't be read"),
    ] {
        github.answers(StatusCode::from_u16(status).unwrap(), body);
        let view = check(&state(&github.url, "0.2.0")).await;
        assert!(view["error"].as_str().unwrap().contains(why), "{view}");
        assert_eq!(view["available"], false);
        assert_eq!(view["checked_at_ms"], Value::Null);
    }

    // Nobody there.
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", gone.local_addr().unwrap());
    drop(gone);
    let state = state(&url, "0.2.0");
    let view = check(&state).await;
    assert!(view["error"].as_str().unwrap().contains("can't be reached"));
}

#[tokio::test]
async fn test_turning_it_off_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = || ConfigStore::new(dir.path().join("daemon.toml"));
    let first = AppState::with_config(OutputKind::Null, store());
    first.restore().await;
    let off = json!({ "automatic": false });
    let (status, view) = call(&first, "POST", "/updates", Some(off)).await;
    assert_eq!((status, &view["automatic"]), (200, &json!(false)));

    let mut next = AppState::with_config(OutputKind::Null, store());
    next.updates = Arc::new(UpdateService::new("http://127.0.0.1:1/", true));
    next.restore().await;
    assert!(!next.updates.view().automatic);
}

#[tokio::test]
async fn test_the_option_wins_over_the_switch() {
    let github = FakeGitHub::start(json!([])).await;
    let mut state = AppState::new(OutputKind::Null);
    state.updates = Arc::new(UpdateService::new(&github.url, false));
    let (_, view) = call(&state, "GET", "/updates", None).await;
    assert_eq!(view["automatic"], false);
    assert_eq!(view["automatic_allowed"], false);
    let on = json!({ "automatic": true });
    let (status, answer) = call(&state, "POST", "/updates", Some(on)).await;
    assert_eq!(status, 409);
    assert!(answer["error"]
        .as_str()
        .unwrap()
        .contains("--no-update-check"));
    // Somebody who asks still gets an answer.
    assert!(check(&state).await["checked_at_ms"].is_u64());
}
