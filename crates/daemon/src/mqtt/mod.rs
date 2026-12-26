// SPDX-License-Identifier: Apache-2.0

//! Home Assistant, through an MQTT broker.
//!
//! - `GET /api/v1/mqtt`: the broker and whether the daemon is connected.
//! - `POST /api/v1/mqtt`: set the broker, or `"broker": ""` to turn it off.
//!
//! Off until a broker is set. Then the daemon connects to it, describes
//! itself with Home Assistant's MQTT discovery ([`entities`]), keeps the
//! states up to date from the [event bus](crate::events) and does what
//! arrives on the command topics ([`session`]).
//!
//! Whoever may publish on the broker can do the same as Home Assistant.
//!
//! The settings are kept in the setup file (`[mqtt]`), the password not: it
//! is in a file of its own that only the user can read, so that it is in
//! nothing that shows the setup (the API, events, a copy of the file). It is
//! never logged, and no answer has more than whether there is one.

mod entities;
mod session;

use std::sync::{Arc, Mutex, MutexGuard};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};

use crate::auth::TokenFile;
use crate::receivers::parse_server;
use crate::AppState;
use session::{Goodbye, Login, Session};

pub const DEFAULT_PORT: u16 = 1883;
pub const DEFAULT_BASE_TOPIC: &str = "audio-ninja";
pub const DEFAULT_DISCOVERY_PREFIX: &str = "homeassistant";
/// The password's file, next to the setup file.
pub const PASSWORD_FILE: &str = "mqtt-password";
/// Longest topic prefix, user name and password, in bytes.
const MAX_TOPIC: usize = 128;
const MAX_LOGIN: usize = 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// `[mqtt]` in the setup file. There is no password in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MqttConfig {
    /// `host` or `host:port`; off if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub broker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// What every topic starts with; [`DEFAULT_BASE_TOPIC`] if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_topic: Option<String>,
    /// Home Assistant's discovery prefix; [`DEFAULT_DISCOVERY_PREFIX`] if
    /// absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discovery_prefix: Option<String>,
    /// What Home Assistant recognises this daemon by. Made once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

impl MqttConfig {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn base_topic(&self) -> &str {
        self.base_topic.as_deref().unwrap_or(DEFAULT_BASE_TOPIC)
    }

    pub fn discovery_prefix(&self) -> &str {
        self.discovery_prefix
            .as_deref()
            .unwrap_or(DEFAULT_DISCOVERY_PREFIX)
    }

    /// Hand edits to the setup file end up here too.
    fn validate(&self) -> Result<(), String> {
        if let Some(b) = &self.broker {
            parse_server(b)?;
        }
        check_topic(self.base_topic())?;
        check_topic(self.discovery_prefix())?;
        if self.username.as_deref().is_some_and(|u| !login_ok(u)) {
            return Err("that user name cannot be used".into());
        }
        Ok(())
    }
}

fn check_topic(topic: &str) -> Result<(), String> {
    let ok = !topic.is_empty()
        && topic.len() <= MAX_TOPIC
        && !topic.starts_with(['/', '$'])
        && !topic.ends_with('/')
        && !topic
            .chars()
            .any(|c| matches!(c, '+' | '#') || c.is_control());
    ok.then_some(()).ok_or_else(|| {
        format!(
            "{topic:?} cannot start a topic: use 1-{MAX_TOPIC} characters without + or #, \
             not starting with $ or / and not ending with /"
        )
    })
}

fn login_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_LOGIN && s.trim() == s && !s.chars().any(char::is_control)
}

/// A password. `Debug` does not show it, and it cannot be serialised.
#[derive(Clone, PartialEq)]
struct Password(String);

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(..)")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    /// No broker is set.
    #[default]
    Off,
    /// Not connected; it keeps trying.
    Connecting,
    Connected,
}

/// How the connection is doing.
#[derive(Clone, Debug, Default)]
struct Status {
    link: Link,
    /// Why it is not connected, or was not last time.
    last_error: Option<String>,
}

/// The connection to the broker; one per daemon, in [`AppState`].
#[derive(Default)]
pub struct MqttService {
    config: Mutex<MqttConfig>,
    password: Mutex<Option<Password>>,
    /// `None` when nothing is saved.
    password_file: Option<TokenFile>,
    status: Arc<Mutex<Status>>,
    /// The running session. Held while the settings change.
    session: tokio::sync::Mutex<Option<Session>>,
}

impl MqttService {
    /// Keep the password next to the setup file at `setup`.
    pub fn saved_with(setup: &std::path::Path) -> Self {
        Self {
            password_file: Some(TokenFile::new(setup.with_file_name(PASSWORD_FILE))),
            ..Self::default()
        }
    }

    /// Take over the saved settings, and connect if a broker is set. Problems
    /// are returned as warnings.
    pub async fn restore(&self, state: &AppState, cfg: &MqttConfig) -> Vec<String> {
        let mut session = self.session.lock().await;
        *lock(&self.config) = cfg.clone();
        if cfg.broker.is_none() {
            return Vec::new();
        }
        if let Err(e) = cfg.validate() {
            return vec![format!("stored MQTT settings ignored: {e}")];
        }
        let mut warnings = Vec::new();
        match self.password_file.as_ref().map(TokenFile::load) {
            Some(Ok(p)) => *lock(&self.password) = p.map(Password),
            Some(Err(e)) => warnings.push(format!("the MQTT password could not be read: {e}")),
            None => {}
        }
        *session = self.connect(state).await;
        warnings
    }

    /// Start a session with the settings as they are now.
    async fn connect(&self, state: &AppState) -> Option<Session> {
        let cfg = lock(&self.config).clone();
        let (host, port) = parse_server(cfg.broker.as_deref()?).ok()?;
        let identity = match cfg.identity.clone() {
            Some(i) => i,
            None => {
                let i = uuid::Uuid::new_v4().simple().to_string();
                lock(&self.config).identity = Some(i.clone());
                let saved = i.clone();
                state.remember(move |c| c.mqtt.identity = Some(saved)).await;
                i
            }
        };
        // A discovery id takes letters, digits, _ and -.
        let id: String = identity
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(12)
            .collect();
        *lock(&self.status) = Status {
            link: Link::Connecting,
            last_error: None,
        };
        let login = Login {
            host,
            port: port.unwrap_or(DEFAULT_PORT),
            username: cfg.username.clone(),
            password: lock(&self.password).clone(),
        };
        Some(Session::start(
            state.clone(),
            login,
            &cfg,
            &id,
            self.status.clone(),
        ))
    }

    fn set_password(&self, new: Option<Password>) -> std::io::Result<()> {
        if let Some(file) = &self.password_file {
            match &new {
                Some(p) => file.save(&p.0)?,
                None => match std::fs::remove_file(file.path()) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                },
            }
        }
        *lock(&self.password) = new;
        Ok(())
    }

    /// What `GET /mqtt` shows.
    pub fn view(&self) -> MqttView {
        let cfg = lock(&self.config).clone();
        let status = lock(&self.status).clone();
        MqttView {
            state: status.link,
            base_topic: cfg.base_topic().into(),
            discovery_prefix: cfg.discovery_prefix().into(),
            broker: cfg.broker,
            username: cfg.username,
            password_set: lock(&self.password).is_some(),
            last_error: status.last_error,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MqttView {
    pub state: Link,
    pub broker: Option<String>,
    pub username: Option<String>,
    /// Whether a password is kept. The password itself is never shown.
    pub password_set: bool,
    pub base_topic: String,
    pub discovery_prefix: String,
    pub last_error: Option<String>,
}

/// What `POST /mqtt` changes; what is left out stays. An empty text sets a
/// value back to its default.
#[derive(Deserialize)]
pub struct MqttUpdate {
    /// `host` or `host:port`; empty to turn it off.
    pub broker: Option<String>,
    pub username: Option<String>,
    /// Forgotten when the broker or the user name changes, unless given.
    pub password: Option<String>,
    pub base_topic: Option<String>,
    pub discovery_prefix: Option<String>,
}

type ApiError = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, msg: impl Into<String>) -> ApiError {
    (code, Json(serde_json::json!({ "error": msg.into() })))
}

/// GET /api/v1/mqtt - The MQTT broker and the connection to it
pub async fn get_mqtt(State(state): State<AppState>) -> Json<MqttView> {
    Json(state.mqtt.view())
}

/// POST /api/v1/mqtt - Set the broker and how to log in
pub async fn set_mqtt(
    State(state): State<AppState>,
    Json(req): Json<MqttUpdate>,
) -> Result<Json<MqttView>, ApiError> {
    let bad = |e: String| error(StatusCode::BAD_REQUEST, e);
    let service = state.mqtt.clone();
    let mut session = service.session.lock().await;
    let old = lock(&service.config).clone();
    let mut new = old.clone();
    let set = |field: &mut Option<String>, value: Option<String>| {
        if let Some(v) = value {
            *field = Some(v.trim().to_string()).filter(|v| !v.is_empty());
        }
    };
    set(&mut new.broker, req.broker);
    set(&mut new.username, req.username);
    set(&mut new.base_topic, req.base_topic);
    set(&mut new.discovery_prefix, req.discovery_prefix);
    new.validate().map_err(bad)?;

    // A password goes only to the broker and user it was given for: who can
    // use the API but not read the password must not have it sent elsewhere.
    let same_login = new.broker == old.broker && new.username == old.username;
    let old_password = lock(&service.password).clone();
    let password = match req.password {
        Some(p) if p.is_empty() => None,
        Some(p) if !login_ok(&p) => {
            let e = "a password cannot start or end with a space, or have control characters";
            return Err(bad(e.into()));
        }
        Some(p) => Some(Password(p)),
        None => old_password.clone().filter(|_| same_login),
    };
    if password.is_some() && new.username.is_none() {
        return Err(bad("a password needs a user name".into()));
    }

    let changed = new != old || password != old_password;
    if !changed && (new.broker.is_none() || lock(&service.status).link == Link::Connected) {
        return Ok(Json(service.view()));
    }
    if let Some(running) = session.take() {
        let same_device =
            new.broker == old.broker && new.discovery_prefix() == old.discovery_prefix();
        running
            .stop(if !same_device {
                Goodbye::Remove
            } else if new.base_topic() != old.base_topic() {
                Goodbye::Clear
            } else {
                Goodbye::Offline
            })
            .await;
    }
    *lock(&service.status) = Status::default();
    let saved = service.set_password(password);
    *lock(&service.config) = new.clone();
    state.remember(move |c| c.mqtt = new).await;
    *session = service.connect(&state).await;
    saved.map_err(|e| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("the MQTT password could not be saved: {e}"),
        )
    })?;
    Ok(Json(service.view()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_topics_that_cannot_be_used() {
        for good in ["audio-ninja", "home/den/audio", "Küche"] {
            assert!(check_topic(good).is_ok(), "{good}");
        }
        let long = "x".repeat(129);
        for bad in ["", "/a", "a/", "a/+", "#", "$SYS", "a\nb", &long] {
            assert!(check_topic(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn test_the_password_is_not_in_debug_output() {
        assert_eq!(
            format!("{:?}", Some(Password("hunter2".into()))),
            "Some(Password(..))"
        );
    }
}
