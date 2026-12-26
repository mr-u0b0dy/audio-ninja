// SPDX-License-Identifier: Apache-2.0

//! The app, served to browsers at `/`.
//!
//! It is the same build the desktop app shows (`crates/gui/ui/`), compiled into
//! the daemon by `build.rs`. Its files are public: they hold no token and
//! nothing about this daemon, so a browser can load them before it has the
//! token, which the app then asks for. Everything it does goes through
//! `/api/v1`, behind the same Origin guard and token check as before.

use axum::{
    http::{header, HeaderName, HeaderValue},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::net::SocketAddr;

/// The built app by path, such as `assets/index-1a2b3c.js`. Empty when the
/// daemon was compiled without it.
static FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/ui_files.rs"));

const INDEX: &str = "index.html";

const NOT_BUILT: &str = "<!doctype html><html lang=\"en\"><title>Audio Ninja</title>\
<p>The daemon works, but it was built without the app. \
Run <code>make ui</code> in the source folder, then build the daemon again.</p></html>\n";

/// Like the desktop app's policy (`crates/gui/tauri.conf.json`): code only from
/// the daemon itself, never inside another page's frame, and requests to any
/// daemon on the network.
const POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob:; connect-src 'self' http: https: ws: wss:; object-src 'none'; \
base-uri 'self'; frame-ancestors 'none'; form-action 'none'";

/// Whether the app was compiled in.
pub fn is_built() -> bool {
    !FILES.is_empty()
}

/// Where a browser on this computer finds the app. A daemon that listens on
/// every address has none of its own, so it is `localhost` there.
pub fn address(listening: SocketAddr) -> String {
    if listening.ip().is_unspecified() {
        format!("http://localhost:{}/", listening.port())
    } else {
        format!("http://{listening}/")
    }
}

/// Add the app's pages to `router`. Call it after `auth::secure`, so that they
/// need no token and the API still does.
pub fn serve<S: Clone + Send + Sync + 'static>(router: Router<S>) -> Router<S> {
    let index = FILES
        .iter()
        .find(|(name, _)| *name == INDEX)
        .map_or(NOT_BUILT.as_bytes(), |(_, bytes)| bytes);
    let router = router.route("/", get(move || async move { answer(INDEX, index) }));
    FILES.iter().fold(router, |router, &(name, bytes)| {
        router.route(
            &format!("/{name}"),
            get(move || async move { answer(name, bytes) }),
        )
    })
}

fn answer(name: &str, bytes: &'static [u8]) -> Response {
    // Vite puts a hash of the content in the names under assets/; everything
    // else has to be asked for again, or an update wouldn't show.
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers: [(HeaderName, HeaderValue); 5] = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static(content_type(name)),
        ),
        (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
        (
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(POLICY),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ),
    ];
    (headers, bytes).into_response()
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "webmanifest" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use tower::util::ServiceExt;

    async fn fetch(path: &str) -> Response {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        serve(Router::new()).oneshot(request).await.unwrap()
    }

    #[tokio::test]
    async fn the_page_opens_whether_or_not_the_app_is_built() {
        let page = fetch("/").await;
        assert_eq!(page.status(), StatusCode::OK);
        let headers = page.headers().clone();
        assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let policy = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(policy.contains("script-src 'self';"));
        assert!(policy.contains("frame-ancestors 'none'"));

        let body = to_bytes(page.into_body(), usize::MAX).await.unwrap();
        let text = std::str::from_utf8(&body).unwrap();
        assert!(text.contains("<title>Audio Ninja</title>"));
    }

    /// Nothing to see in a build without the app, as in CI's Rust jobs.
    #[tokio::test]
    async fn every_file_of_the_app_is_served_with_its_type() {
        for (name, bytes) in FILES {
            let file = fetch(&format!("/{name}")).await;
            assert_eq!(file.status(), StatusCode::OK, "{name}");
            let kind = file.headers()[header::CONTENT_TYPE].clone();
            assert_ne!(kind, "application/octet-stream", "{name}");
            let hashed = name.starts_with("assets/");
            let cache = file.headers()[header::CACHE_CONTROL].to_str().unwrap();
            assert_eq!(cache.contains("immutable"), hashed, "{name}");
            let body = to_bytes(file.into_body(), usize::MAX).await.unwrap();
            assert_eq!(&body[..], *bytes, "{name}");
        }
    }

    #[test]
    fn the_address_shown_is_one_a_browser_can_open() {
        for (listening, shown) in [
            ("127.0.0.1:8080", "http://127.0.0.1:8080/"),
            ("0.0.0.0:9000", "http://localhost:9000/"),
            ("[::]:8080", "http://localhost:8080/"),
            ("[::1]:8080", "http://[::1]:8080/"),
        ] {
            assert_eq!(address(listening.parse().unwrap()), shown);
        }
    }

    #[tokio::test]
    async fn other_paths_are_not_found() {
        for path in ["/assets/", "/../Cargo.toml", "/api-token"] {
            assert_eq!(fetch(path).await.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }
}
