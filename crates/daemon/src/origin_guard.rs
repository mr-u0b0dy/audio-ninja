// SPDX-License-Identifier: Apache-2.0

//! Which web pages may call the daemon's HTTP API.
//!
//! Requests from this computer don't need the API token by default (see
//! `auth.rs`), so anything running locally can drive the daemon. Native
//! clients (the CLI, scripts, `curl`) send no `Origin` header and are
//! unaffected. Browsers do send one, and any web page the user happens to
//! visit can make their browser call `http://127.0.0.1:8080`.
//! A permissive CORS policy let those pages read every response; and even
//! without CORS, a page can fire "simple" cross-origin requests such as an
//! empty `POST /transport/play` that never get a preflight. So requests that
//! carry an `Origin` the daemon doesn't know are refused outright, and CORS
//! only answers for the known ones.

use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};

/// Origins the bundled GUI's webview sends. Tauri 2 serves the app from
/// `tauri://localhost` on Linux and macOS and `http://tauri.localhost` on
/// Windows (the GUI doesn't set `useHttpsScheme`).
pub const GUI_ORIGINS: &[&str] = &["tauri://localhost", "http://tauri.localhost"];

/// The browser origins allowed to call the API: the GUI's, plus any the
/// daemon was started with (`--allow-origin`).
#[derive(Clone, Debug)]
pub struct AllowedOrigins(Arc<Vec<HeaderValue>>);

impl AllowedOrigins {
    pub fn new<I, S>(extra: I) -> Result<Self, header::InvalidHeaderValue>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut origins = Vec::new();
        for origin in GUI_ORIGINS.iter().map(|o| o.to_string()).chain(
            extra
                .into_iter()
                .map(|o| o.as_ref().trim_end_matches('/').to_string()),
        ) {
            origins.push(HeaderValue::from_str(&origin)?);
        }
        Ok(Self(Arc::new(origins)))
    }

    pub fn contains(&self, origin: &HeaderValue) -> bool {
        self.0.iter().any(|allowed| allowed == origin)
    }

    /// CORS that answers only for the allowed origins.
    pub fn cors_layer(&self) -> CorsLayer {
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(self.0.iter().cloned()))
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
    }
}

/// Middleware: refuses any request whose `Origin` header isn't allowed.
/// Requests without an `Origin` (native clients) pass through.
pub async fn reject_unknown_origins(
    State(allowed): State<AllowedOrigins>,
    request: Request,
    next: Next,
) -> Response {
    if let Some(origin) = request.headers().get(header::ORIGIN) {
        if !allowed.contains(origin) {
            return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
        }
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, middleware, routing::post, Router};
    use tower::util::ServiceExt;

    fn app(extra: &[&str]) -> Router {
        let allowed = AllowedOrigins::new(extra.iter().copied()).unwrap();
        Router::new()
            .route("/play", post(|| async { "played" }))
            .layer(middleware::from_fn_with_state(
                allowed.clone(),
                reject_unknown_origins,
            ))
            .layer(allowed.cors_layer())
    }

    async fn post_with_origin(app: Router, origin: Option<&str>) -> Response {
        let mut request = Request::builder().method("POST").uri("/play");
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        app.oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn native_clients_without_an_origin_are_allowed() {
        let response = post_with_origin(app(&[]), None).await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_gui_is_allowed_on_every_platform() {
        for origin in GUI_ORIGINS {
            let response = post_with_origin(app(&[]), Some(origin)).await;
            assert_eq!(response.status(), StatusCode::OK, "{origin}");
            assert_eq!(
                response
                    .headers()
                    .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                    .unwrap(),
                origin
            );
        }
    }

    #[tokio::test]
    async fn an_unknown_web_page_is_refused() {
        let response = post_with_origin(app(&[]), Some("https://evil.example")).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
    }

    #[tokio::test]
    async fn an_extra_origin_can_be_allowed() {
        let response = post_with_origin(
            app(&["http://localhost:5173/"]),
            Some("http://localhost:5173"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
}
