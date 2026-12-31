// SPDX-License-Identifier: Apache-2.0

//! The API token check, with the daemon's real handlers and layers. The peer
//! address is injected, so these tests can act as a device on the network.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::Value;
use tower::util::ServiceExt;

use audio_ninja_daemon::{
    api,
    auth::{self, ApiAuth, TokenFile, TOKEN_FILE_NAME},
    origin_guard::{AllowedOrigins, GUI_ORIGINS},
    pairing, ui, AppState, OutputKind,
};

const LAN_PEER: &str = "192.168.1.20:51000";
const LOCAL_PEER: &str = "127.0.0.1:51000";

fn app(auth: Arc<ApiAuth>) -> Router {
    app_on("192.168.1.10:8080", auth)
}

fn app_on(listens_on: &str, auth: Arc<ApiAuth>) -> Router {
    let routes = Router::new()
        .route("/api/v1/status", get(api::status))
        .route("/api/v1/transport/play", post(api::transport_play))
        // Stand-in for A4's WebSocket route: only the token check matters here.
        .route(auth::EVENTS_PATH, get(|| async { "events" }))
        // Stand-in for A5's audio stream, which checks its own stream token.
        .route("/stream/{file}", get(|| async { "audio" }))
        .merge(auth::routes(auth.clone()))
        .merge(pairing::routes(auth.clone(), listens_on.parse().unwrap()));
    let origins = AllowedOrigins::new(Vec::<String>::new()).unwrap();
    ui::serve(auth::secure(routes, auth, &origins)).with_state(AppState::new(OutputKind::Null))
}

struct Call<'a> {
    method: &'a str,
    path: &'a str,
    peer: Option<&'a str>,
    token: Option<&'a str>,
    origin: Option<&'a str>,
}

impl<'a> Call<'a> {
    fn get(path: &'a str) -> Self {
        Self {
            method: "GET",
            path,
            peer: Some(LAN_PEER),
            token: None,
            origin: None,
        }
    }
    fn post(path: &'a str) -> Self {
        Self {
            method: "POST",
            ..Self::get(path)
        }
    }
    fn from(mut self, peer: Option<&'a str>) -> Self {
        self.peer = peer;
        self
    }
    fn token(mut self, token: &'a str) -> Self {
        self.token = Some(token);
        self
    }
    fn origin(mut self, origin: &'a str) -> Self {
        self.origin = Some(origin);
        self
    }

    async fn send(self, app: Router) -> Response<Body> {
        let mut request = Request::builder().method(self.method).uri(self.path);
        if let Some(token) = self.token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        if let Some(origin) = self.origin {
            request = request.header(header::ORIGIN, origin);
        }
        let mut request = request.body(Body::empty()).unwrap();
        if let Some(peer) = self.peer {
            let addr: SocketAddr = peer.parse().unwrap();
            request.extensions_mut().insert(ConnectInfo(addr));
        }
        app.oneshot(request).await.unwrap()
    }
}

async fn json(response: Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn remote_access(token: &str) -> Arc<ApiAuth> {
    Arc::new(ApiAuth::new(Some(token.into()), true, None))
}

#[tokio::test]
async fn a_device_on_the_network_without_the_token_gets_401() {
    let app = app(remote_access("s3cret"));
    for call in [
        Call::get("/api/v1/status"),
        Call::post("/api/v1/transport/play"),
    ] {
        let response = call.send(app.clone()).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
        let body = json(response).await;
        assert!(body["error"].as_str().unwrap().contains("token"), "{body}");
    }
}

#[tokio::test]
async fn a_device_on_the_network_with_a_wrong_token_gets_401() {
    let response = Call::get("/api/v1/status")
        .token("guess")
        .send(app(remote_access("s3cret")))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(json(response).await["error"]
        .as_str()
        .unwrap()
        .contains("wrong"));
}

#[tokio::test]
async fn a_device_on_the_network_with_the_token_gets_200() {
    let app = app(remote_access("s3cret"));
    let response = Call::get("/api/v1/status")
        .token("s3cret")
        .send(app.clone())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["status"], "running");

    let response = Call::post("/api/v1/transport/play")
        .token("s3cret")
        .send(app)
        .await;
    assert_ne!(response.status(), StatusCode::UNAUTHORIZED);
    assert_ne!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn this_computer_needs_no_token_unless_configured() {
    let response = Call::get("/api/v1/status")
        .from(Some(LOCAL_PEER))
        .send(app(remote_access("s3cret")))
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let strict = Arc::new(ApiAuth::new(Some("s3cret".into()), false, None));
    let response = Call::get("/api/v1/status")
        .from(Some(LOCAL_PEER))
        .send(app(strict.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = Call::get("/api/v1/status")
        .from(Some(LOCAL_PEER))
        .token("s3cret")
        .send(app(strict))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn with_remote_access_off_the_network_is_refused() {
    // Loopback bind, no token file: nothing from elsewhere gets in.
    let auth = Arc::new(ApiAuth::new(None, true, None));
    let response = Call::get("/api/v1/status")
        .token("")
        .send(app(auth.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = Call::get("/api/v1/status").from(None).send(app(auth)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_gui_can_read_a_401_and_unknown_pages_still_get_403() {
    let app = app(remote_access("s3cret"));
    let response = Call::get("/api/v1/status")
        .origin(GUI_ORIGINS[0])
        .send(app.clone())
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        GUI_ORIGINS[0]
    );

    // The Origin guard answers first, token or not.
    let response = Call::get("/api/v1/status")
        .origin("https://evil.example")
        .token("s3cret")
        .send(app)
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_gui_may_send_the_authorization_header() {
    let mut request = Request::builder()
        .method("OPTIONS")
        .uri("/api/v1/status")
        .header(header::ORIGIN, GUI_ORIGINS[0])
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
        .body(Body::empty())
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(LAN_PEER.parse::<SocketAddr>().unwrap()));
    let response = app(remote_access("s3cret")).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let allowed = response.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap()
        .to_ascii_lowercase();
    assert!(allowed.contains("authorization"), "{allowed}");
}

#[tokio::test]
async fn a_browser_on_the_network_gets_the_app_but_not_the_token() {
    let app = app(remote_access("s3cret"));
    let page = Call::get("/").send(app.clone()).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(page.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    let body = axum::body::to_bytes(page.into_body(), 1 << 20)
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&body).contains("s3cret"));

    // The page may call the API it came from, with the token.
    let own_page = |token: Option<&str>| {
        let mut request = Request::builder()
            .method("POST")
            .uri("/api/v1/transport/play")
            .header(header::HOST, "192.168.1.10:8080")
            .header(header::ORIGIN, "http://192.168.1.10:8080");
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let mut request = request.body(Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(LAN_PEER.parse::<SocketAddr>().unwrap()));
        app.clone().oneshot(request)
    };
    let refused = own_page(None).await.unwrap().status();
    assert_eq!(refused, StatusCode::UNAUTHORIZED);
    let played = own_page(Some("s3cret")).await.unwrap().status();
    assert_ne!(played, StatusCode::UNAUTHORIZED);
    assert_ne!(played, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rotating_the_token_retires_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(TOKEN_FILE_NAME);
    let (auth, _) = ApiAuth::setup(Some(TokenFile::new(&path)), true, true).unwrap();
    let old = auth.token().unwrap().to_string();
    let app = app(Arc::new(auth));

    let response = Call::post("/api/v1/auth/token/rotate")
        .send(app.clone())
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = Call::post("/api/v1/auth/token/rotate")
        .token(&old)
        .send(app.clone())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    let new = body["token"].as_str().unwrap().to_string();
    assert_eq!(body["saved"], true);
    assert_ne!(new, old);
    assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), new);

    let response = Call::get("/api/v1/status")
        .token(&old)
        .send(app.clone())
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = Call::get("/api/v1/status").token(&new).send(app).await;
    assert_eq!(response.status(), StatusCode::OK);
}

async fn status_of(app: Router, uri: &str, protocol: Option<&str>) -> StatusCode {
    let mut request = Request::builder().uri(uri);
    if let Some(p) = protocol {
        request = request.header(header::SEC_WEBSOCKET_PROTOCOL, p);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(LAN_PEER.parse::<SocketAddr>().unwrap()));
    app.oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn the_events_stream_takes_the_token_the_websocket_way() {
    let app = app(remote_access("s3cret"));
    let events = auth::EVENTS_PATH;
    assert_eq!(
        status_of(app.clone(), events, None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status_of(app.clone(), &format!("{events}?access_token=s3cret"), None).await,
        StatusCode::OK
    );
    assert_eq!(
        status_of(
            app.clone(),
            &format!("{events}?topics=transport&access_token=nope"),
            None
        )
        .await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status_of(app.clone(), events, Some("audio-ninja, bearer.s3cret")).await,
        StatusCode::OK
    );
    assert_eq!(
        status_of(app.clone(), events, Some("bearer.nope")).await,
        StatusCode::UNAUTHORIZED
    );
    // Only the events stream: other routes still need the header.
    assert_eq!(
        status_of(
            app,
            "/api/v1/status?access_token=s3cret",
            Some("bearer.s3cret")
        )
        .await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn audio_streams_are_left_to_their_own_stream_token() {
    let app = app(remote_access("s3cret"));
    assert_eq!(
        status_of(app.clone(), "/stream/http:zone.wav?t=abc", None).await,
        StatusCode::OK
    );
    // Only that prefix: the API around it still needs the token.
    assert_eq!(
        status_of(app, "/api/v1/stream/x", None).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn pairing_tells_only_who_may_know() {
    const PAIRING: &str = "/api/v1/auth/pairing";
    let app = app(remote_access("s3cret"));
    let response = Call::get(PAIRING).send(app.clone()).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(!json(response).await.to_string().contains("s3cret"));

    let here = Call::get(PAIRING).from(Some(LOCAL_PEER));
    for call in [Call::get(PAIRING).token("s3cret"), here] {
        let response = call.send(app.clone()).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            json(response).await,
            serde_json::json!({
                "open": true,
                "addresses": ["http://192.168.1.10:8080"],
                "token": "s3cret",
            })
        );
    }
}

#[tokio::test]
async fn there_is_nothing_to_pair_with_on_a_daemon_that_keeps_to_itself() {
    // It may have a token from an earlier start.
    let app = app_on("127.0.0.1:8080", remote_access("s3cret"));
    let response = Call::get("/api/v1/auth/pairing")
        .from(Some(LOCAL_PEER))
        .send(app)
        .await;
    assert_eq!(
        json(response).await,
        serde_json::json!({ "open": false, "addresses": [], "token": null })
    );
}
