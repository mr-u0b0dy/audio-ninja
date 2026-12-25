// SPDX-License-Identifier: Apache-2.0

//! Who may call the daemon's HTTP API.
//!
//! The daemon listens on `127.0.0.1` unless told otherwise, so by default only
//! programs on the same computer reach it. Remote access (another phone,
//! laptop or tablet on the network) has to be turned on with `--bind` or
//! `[api] bind` in the setup file, and every request that does not come from
//! this computer must then carry `Authorization: Bearer <token>`.
//!
//! The token lives in a file next to the setup file (`api-token`), readable
//! only by its owner on Unix. The daemon creates it the first time it needs
//! one. Requests from this computer (loopback) don't need the token unless
//! `--require-token-for-loopback` (or `[api] require_token_for_loopback`) is
//! set, which matters when a reverse proxy on the same machine forwards
//! requests from the network.
//!
//! Browsers can't set `Authorization` on a WebSocket, so the live events
//! stream (`/api/v1/events`, and only it) also takes the token as an
//! `access_token` query parameter or a `bearer.<token>` entry in
//! `Sec-WebSocket-Protocol`.
//!
//! HTTP audio streams under `/stream/` (A5) are pulled by Cast and DLNA
//! renderers that can't send a bearer token; those routes check their own
//! per-stream token in the URL instead, so this check leaves them alone. A
//! route added under `/stream/` must do the same.
//!
//! This sits behind the Origin guard (`origin_guard.rs`), which still refuses
//! web pages the daemon doesn't know, token or not.

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::origin_guard::{reject_unknown_origins, AllowedOrigins};

/// The one route that may carry the token outside `Authorization`.
pub const EVENTS_PATH: &str = "/api/v1/events";

/// Routes under this prefix check their own per-stream token (A5's HTTP
/// audio streams) and skip the API token.
pub const STREAM_PREFIX: &str = "/stream/";

/// Name of the token file, kept next to the setup file.
pub const TOKEN_FILE_NAME: &str = "api-token";

/// Where the token is kept for a given setup file.
pub fn token_path_for(config: &Path) -> PathBuf {
    config.with_file_name(TOKEN_FILE_NAME)
}

/// A new random token: 64 hex characters (two random v4 UUIDs, 244 random
/// bits from the operating system's generator).
pub fn generate_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Whether `ip` is this computer: 127.0.0.0/8, `::1`, or an IPv4-mapped
/// loopback address.
pub fn is_loopback(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

/// The token file on disk.
#[derive(Clone, Debug)]
pub struct TokenFile {
    path: PathBuf,
}

impl TokenFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The stored token; `None` if there is no file or it is empty. On Unix a
    /// file that others can read is made owner-only again.
    pub fn load(&self) -> io::Result<Option<String>> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&self.path)?.permissions().mode();
            if mode & 0o077 != 0 {
                tracing::warn!(
                    "{} could be read by other users; made it owner-only",
                    self.path.display()
                );
                std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))?;
            }
        }
        let token = text.trim();
        Ok((!token.is_empty()).then(|| token.to_string()))
    }

    /// Write `token`: a temporary owner-only file, flushed, then renamed over
    /// the old one.
    pub fn save(&self, token: &str) -> io::Result<()> {
        use std::io::Write;

        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(".tmp");
        let tmp = self.path.with_file_name(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        #[cfg(unix)]
        {
            // `mode` only applies to new files; a leftover temp file keeps its own.
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(token.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &self.path)
    }
}

/// Where the token in use came from, for the startup log.
#[derive(Debug, PartialEq)]
pub enum TokenSource {
    /// Read from this file.
    Loaded(PathBuf),
    /// Made now and saved to this file.
    Created(PathBuf),
    /// Made now and not saved (`--no-config`): only the log shows it.
    Unsaved(String),
    /// No token: remote access is off and loopback is exempt.
    None,
}

/// The token check and its settings.
#[derive(Debug)]
pub struct ApiAuth {
    token: RwLock<Option<Arc<str>>>,
    loopback_exempt: bool,
    file: Option<TokenFile>,
}

impl ApiAuth {
    pub fn new(token: Option<String>, loopback_exempt: bool, file: Option<TokenFile>) -> Self {
        Self {
            token: RwLock::new(token.map(Arc::from)),
            loopback_exempt,
            file,
        }
    }

    /// Load the token from `file`, making one if `needed` and there is none.
    pub fn setup(
        file: Option<TokenFile>,
        needed: bool,
        loopback_exempt: bool,
    ) -> io::Result<(Self, TokenSource)> {
        let (token, source) = match &file {
            Some(f) => match f.load()? {
                Some(t) => (Some(t), TokenSource::Loaded(f.path().to_path_buf())),
                None if needed => {
                    let t = generate_token();
                    f.save(&t)?;
                    (Some(t), TokenSource::Created(f.path().to_path_buf()))
                }
                None => (None, TokenSource::None),
            },
            None if needed => {
                let t = generate_token();
                (Some(t.clone()), TokenSource::Unsaved(t))
            }
            None => (None, TokenSource::None),
        };
        Ok((Self::new(token, loopback_exempt, file), source))
    }

    /// The token in use, if any.
    pub fn token(&self) -> Option<Arc<str>> {
        self.token.read().ok().and_then(|t| t.clone())
    }

    pub fn loopback_exempt(&self) -> bool {
        self.loopback_exempt
    }

    /// Whether a request from `peer` (unknown: `None`) with this
    /// `Authorization` header may go through.
    pub fn allows(&self, peer: Option<IpAddr>, authorization: Option<&HeaderValue>) -> bool {
        self.allows_token(peer, authorization.and_then(bearer))
    }

    /// Like [`ApiAuth::allows`], with the token already taken from the
    /// request.
    pub fn allows_token(&self, peer: Option<IpAddr>, given: Option<&str>) -> bool {
        if self.loopback_exempt && peer.is_some_and(is_loopback) {
            return true;
        }
        let (Some(expected), Some(given)) = (self.token(), given) else {
            return false;
        };
        same_bytes(expected.as_bytes(), given.as_bytes())
    }

    /// Replace the token with a new one, saving it first when there is a
    /// file. Returns the new token and whether it was saved.
    pub fn rotate(&self) -> io::Result<(String, bool)> {
        let token = generate_token();
        if let Some(file) = &self.file {
            file.save(&token)?;
        }
        let mut current = self
            .token
            .write()
            .map_err(|_| io::Error::other("token lock poisoned"))?;
        *current = Some(Arc::from(token.as_str()));
        Ok((token, self.file.is_some()))
    }
}

/// The token in an `Authorization: Bearer <token>` header.
fn bearer(value: &HeaderValue) -> Option<&str> {
    let (scheme, token) = value.to_str().ok()?.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|t| !t.is_empty())
}

/// The token a WebSocket client sent the browser way: `?access_token=` or a
/// `bearer.<token>` entry in `Sec-WebSocket-Protocol`.
fn websocket_token(request: &Request) -> Option<String> {
    let from_query = request.uri().query().and_then(|q| {
        q.split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(k, _)| *k == "access_token")
            .map(|(_, v)| v.to_string())
    });
    from_query
        .or_else(|| {
            request
                .headers()
                .get_all(header::SEC_WEBSOCKET_PROTOCOL)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .flat_map(|v| v.split(','))
                .map(str::trim)
                .find_map(|p| p.strip_prefix("bearer."))
                .map(str::to_string)
        })
        .filter(|t| !t.is_empty())
}

/// Compare without stopping at the first difference, so the time taken says
/// nothing about how much of a guess was right.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Middleware: refuses requests that need the token and don't carry it.
/// A request without connection info counts as remote.
pub async fn require_token(
    State(auth): State<Arc<ApiAuth>>,
    request: Request,
    next: Next,
) -> Response {
    if request.uri().path().starts_with(STREAM_PREFIX) {
        return next.run(request).await;
    }
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());
    let header_token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(bearer)
        .map(str::to_string);
    let token = header_token.or_else(|| {
        (request.uri().path() == EVENTS_PATH)
            .then(|| websocket_token(&request))
            .flatten()
    });
    if auth.allows_token(peer, token.as_deref()) {
        return next.run(request).await;
    }
    let message = if request.headers().contains_key(header::AUTHORIZATION) {
        "the API token is wrong"
    } else {
        "this request needs the API token (Authorization: Bearer <token>); \
         run `audio-ninja token show` on the daemon computer"
    };
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer")],
        Json(serde_json::json!({ "error": message })),
    )
        .into_response()
}

/// `POST /api/v1/auth/token/rotate`: make a new token; the old one stops
/// working at once.
async fn rotate_token(State(auth): State<Arc<ApiAuth>>) -> Response {
    match tokio::task::spawn_blocking(move || auth.rotate()).await {
        Ok(Ok((token, saved))) => {
            Json(serde_json::json!({ "token": token, "saved": saved })).into_response()
        }
        Ok(Err(e)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("could not save the new token: {e}") })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// The auth routes, ready to merge into the API router.
pub fn routes<S: Clone + Send + Sync + 'static>(auth: Arc<ApiAuth>) -> Router<S> {
    Router::new()
        .route("/api/v1/auth/token/rotate", post(rotate_token))
        .with_state(auth)
}

/// Wrap `router` in the checks every request passes, outermost first: CORS
/// (answers preflights, and adds headers to every answer, errors included),
/// the Origin guard (403 for unknown web pages), then the token (401).
pub fn secure<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    auth: Arc<ApiAuth>,
    origins: &AllowedOrigins,
) -> Router<S> {
    router
        .layer(middleware::from_fn_with_state(auth, require_token))
        .layer(middleware::from_fn_with_state(
            origins.clone(),
            reject_unknown_origins,
        ))
        .layer(origins.cors_layer())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    const LAN: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));

    fn bearer_header(token: &str) -> HeaderValue {
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap()
    }

    #[test]
    fn tokens_are_long_random_hex() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn loopback_addresses_are_recognised() {
        assert!(is_loopback(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(is_loopback(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2))));
        assert!(is_loopback(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(is_loopback("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_loopback(LAN));
        assert!(!is_loopback("::ffff:192.168.1.20".parse().unwrap()));
    }

    #[test]
    fn loopback_is_exempt_only_when_configured() {
        let exempt = ApiAuth::new(Some("t".into()), true, None);
        assert!(exempt.allows(Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), None));
        let strict = ApiAuth::new(Some("t".into()), false, None);
        assert!(!strict.allows(Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), None));
        assert!(strict.allows(
            Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            Some(&bearer_header("t"))
        ));
    }

    #[test]
    fn remote_requests_need_the_right_token() {
        let auth = ApiAuth::new(Some("secret".into()), true, None);
        assert!(!auth.allows(Some(LAN), None));
        assert!(!auth.allows(Some(LAN), Some(&bearer_header("wrong"))));
        assert!(!auth.allows(Some(LAN), Some(&bearer_header("secre"))));
        assert!(!auth.allows(Some(LAN), Some(&HeaderValue::from_static("Basic secret"))));
        assert!(auth.allows(Some(LAN), Some(&bearer_header("secret"))));
        assert!(auth.allows(Some(LAN), Some(&HeaderValue::from_static("bearer secret"))));
    }

    #[test]
    fn unknown_peer_counts_as_remote() {
        let auth = ApiAuth::new(Some("secret".into()), true, None);
        assert!(!auth.allows(None, None));
        assert!(auth.allows(None, Some(&bearer_header("secret"))));
    }

    #[test]
    fn without_a_token_remote_requests_are_refused() {
        let auth = ApiAuth::new(None, true, None);
        assert!(!auth.allows(Some(LAN), Some(&bearer_header(""))));
        assert!(!auth.allows(Some(LAN), Some(&bearer_header("anything"))));
    }

    #[test]
    fn setup_creates_the_file_only_when_needed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join(TOKEN_FILE_NAME);

        let (auth, source) = ApiAuth::setup(Some(TokenFile::new(&path)), false, true).unwrap();
        assert_eq!(source, TokenSource::None);
        assert!(auth.token().is_none());
        assert!(!path.exists());

        let (auth, source) = ApiAuth::setup(Some(TokenFile::new(&path)), true, true).unwrap();
        assert_eq!(source, TokenSource::Created(path.clone()));
        let token = auth.token().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), &*token);

        // Later starts reuse it, needed or not.
        let (again, source) = ApiAuth::setup(Some(TokenFile::new(&path)), false, true).unwrap();
        assert_eq!(source, TokenSource::Loaded(path.clone()));
        assert_eq!(again.token(), Some(token));
    }

    #[test]
    fn setup_without_a_file_makes_an_unsaved_token() {
        let (auth, source) = ApiAuth::setup(None, true, true).unwrap();
        let token = auth.token().unwrap();
        assert_eq!(source, TokenSource::Unsaved(token.to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn the_token_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = TokenFile::new(dir.path().join(TOKEN_FILE_NAME));
        file.save("abc").unwrap();
        let mode = std::fs::metadata(file.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(file.load().unwrap().as_deref(), Some("abc"));
        let mode = std::fs::metadata(file.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn rotate_replaces_the_token_in_memory_and_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(TOKEN_FILE_NAME);
        let (auth, _) = ApiAuth::setup(Some(TokenFile::new(&path)), true, true).unwrap();
        let old = auth.token().unwrap();
        let (new, saved) = auth.rotate().unwrap();
        assert!(saved);
        assert_ne!(&*old, new);
        assert_eq!(auth.token().as_deref(), Some(new.as_str()));
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), new);
        assert!(!auth.allows(Some(LAN), Some(&bearer_header(&old))));
        assert!(auth.allows(Some(LAN), Some(&bearer_header(&new))));
    }

    #[test]
    fn token_file_sits_next_to_the_setup_file() {
        assert_eq!(
            token_path_for(Path::new("conf/audio-ninja/daemon.toml")),
            Path::new("conf/audio-ninja").join(TOKEN_FILE_NAME)
        );
    }
}
