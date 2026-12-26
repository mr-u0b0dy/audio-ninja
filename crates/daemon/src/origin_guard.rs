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
//!
//! The app the daemon serves at `/` (`ui.rs`) is known by its `Origin` being
//! the address the request was sent to. That alone would let in DNS rebinding:
//! a site can point its own name at 127.0.0.1 and then sends matching headers,
//! from this computer, where no token is needed. So it only counts for
//! addresses a stranger can't own: numbers and local names. A daemon behind a
//! public name (a reverse proxy) needs `--allow-origin`.

use axum::{
    extract::{Request, State},
    http::{header, uri::Authority, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};

/// Origins the desktop app's webview sends. Tauri 2 serves the app from
/// `tauri://localhost` on Linux and macOS and `http://tauri.localhost` on
/// Windows (it doesn't set `useHttpsScheme`).
pub const GUI_ORIGINS: &[&str] = &["tauri://localhost", "http://tauri.localhost"];

/// The browser origins allowed to call the API: the desktop app's, plus any
/// the daemon was started with (`--allow-origin`).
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

/// Whether `origin` is the page this daemon serves itself: `http://` and the
/// `Host` the request went to, at an address only the local network can give out.
fn is_own_page(origin: &HeaderValue, host: Option<&HeaderValue>) -> bool {
    let (Ok(origin), Some(Ok(host))) = (origin.to_str(), host.map(HeaderValue::to_str)) else {
        return false;
    };
    origin
        .strip_prefix("http://")
        .is_some_and(|from| from.eq_ignore_ascii_case(host))
        && is_local_name(host)
}

/// Whether `host` (`name[:port]`) is an IP address or a name that public DNS
/// can't point here: one without a dot, or in a domain kept for local use.
fn is_local_name(host: &str) -> bool {
    let Ok(authority) = host.parse::<Authority>() else {
        return false;
    };
    let name = authority.host().to_ascii_lowercase();
    if let Some(v6) = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
        return v6.parse::<Ipv6Addr>().is_ok();
    }
    const LOCAL_DOMAINS: [&str; 5] = [".local", ".localhost", ".lan", ".internal", ".home.arpa"];
    name.parse::<Ipv4Addr>().is_ok()
        || (!name.is_empty() && !name.contains('.'))
        || LOCAL_DOMAINS.iter().any(|domain| name.ends_with(domain))
}

/// Middleware: refuses any request whose `Origin` header isn't allowed or the
/// daemon's own page. Requests without an `Origin` (native clients) pass
/// through.
pub async fn reject_unknown_origins(
    State(allowed): State<AllowedOrigins>,
    request: Request,
    next: Next,
) -> Response {
    if let Some(origin) = request.headers().get(header::ORIGIN) {
        if !allowed.contains(origin) && !is_own_page(origin, request.headers().get(header::HOST)) {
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

    async fn post_to(host: &str, origin: &str) -> StatusCode {
        let request = Request::builder()
            .method("POST")
            .uri("/play")
            .header(header::HOST, host)
            .header(header::ORIGIN, origin)
            .body(Body::empty())
            .unwrap();
        app(&[]).oneshot(request).await.unwrap().status()
    }

    #[tokio::test]
    async fn the_page_the_daemon_serves_is_allowed_at_every_local_address() {
        for host in [
            "127.0.0.1:8080",
            "localhost:8080",
            "192.168.1.20:8080",
            "192.168.1.20",
            "[::1]:8080",
            "[fd00::20]:8080",
            "studio:8080",
            "Studio.local:8080",
            "studio.home.arpa:8080",
        ] {
            let origin = format!("http://{host}");
            assert_eq!(post_to(host, &origin).await, StatusCode::OK, "{host}");
        }
    }

    #[tokio::test]
    async fn a_page_from_another_address_is_not_the_daemons_own() {
        for origin in [
            "http://127.0.0.1:5173",
            "http://192.168.1.21:8080",
            "http://localhost:8080",
            "https://127.0.0.1:8080",
            "null",
        ] {
            let status = post_to("127.0.0.1:8080", origin).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{origin}");
        }
    }

    /// DNS rebinding: the site's own name leads to this computer, so its page
    /// sends headers that match.
    #[tokio::test]
    async fn a_public_name_that_points_here_is_refused() {
        for host in [
            "evil.example:8080",
            "evil.example",
            "local.evil.example:8080",
            "127.0.0.1.evil.example:8080",
            "evil.example.:8080",
        ] {
            let status = post_to(host, &format!("http://{host}")).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{host}");
        }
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
