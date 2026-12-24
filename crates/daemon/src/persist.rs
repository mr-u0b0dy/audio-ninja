// SPDX-License-Identifier: Apache-2.0

//! The daemon's setup on disk: layout, default sink, routes and processing.
//!
//! The file holds the setup as the user chose it. A section that cannot be
//! applied at startup (say, routes to a device that is unplugged) stays in
//! the file, so it comes back with the device.

use std::path::{Path, PathBuf};

use audio_ninja::router::Route;
use audio_ninja::SpeakerLayout;
use serde::{Deserialize, Serialize};

use crate::processing::ProcessingConfig;

pub const CONFIG_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonConfig {
    pub version: u32,
    /// The sink auto routing plays to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_sink: Option<String>,
    pub processing: ProcessingConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<SpeakerLayout>,
    /// Manual routing; empty means auto.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<Route>,
    /// HTTP audio streams (`http:<name>` sinks). Added after config
    /// version 1 shipped; files without it load as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub http_streams: Vec<HttpStreamConfig>,
    /// Stereo-zone sinks playing a downmix of the whole layout.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<String>,
}

/// One saved HTTP audio stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpStreamConfig {
    pub name: String,
    /// How much its players are expected to buffer.
    #[serde(default = "default_stream_buffer_ms")]
    pub buffer_ms: u32,
}

fn default_stream_buffer_ms() -> u32 {
    audio_ninja::sink::http_stream::DEFAULT_BUFFER_MS
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            default_sink: None,
            processing: ProcessingConfig::default(),
            layout: None,
            routes: Vec::new(),
            http_streams: Vec::new(),
            zones: Vec::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a valid config file ({reason}); it was moved to {moved_to}")]
    Invalid {
        path: PathBuf,
        reason: String,
        moved_to: PathBuf,
    },
    #[error("{path} was written by a newer version (config version {version})")]
    TooNew { path: PathBuf, version: u32 },
    #[error("could not encode the config: {0}")]
    Encode(String),
}

/// Where the config lives.
#[derive(Clone, Debug)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `<platform config dir>/audio-ninja/daemon.toml`, if the platform has one.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("audio-ninja").join("daemon.toml"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read the config; `None` if there is no file yet.
    ///
    /// A file that cannot be parsed is moved aside to `<name>.invalid`, so
    /// the next save does not overwrite what the user wrote.
    pub fn load(&self) -> Result<Option<DaemonConfig>, ConfigError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(ConfigError::Io {
                    path: self.path.clone(),
                    source,
                })
            }
        };
        match toml::from_str::<DaemonConfig>(&text) {
            Ok(cfg) if cfg.version > CONFIG_VERSION => Err(ConfigError::TooNew {
                path: self.path.clone(),
                version: cfg.version,
            }),
            Ok(cfg) => Ok(Some(cfg)),
            Err(e) => {
                let moved_to = self.sibling("invalid");
                std::fs::rename(&self.path, &moved_to).map_err(|source| ConfigError::Io {
                    path: self.path.clone(),
                    source,
                })?;
                Err(ConfigError::Invalid {
                    path: self.path.clone(),
                    reason: e.message().to_string(),
                    moved_to,
                })
            }
        }
    }

    /// Write the config: a temporary file in the same directory, flushed to
    /// disk, then renamed over the old one, so a crash never leaves half a
    /// file.
    pub fn save(&self, cfg: &DaemonConfig) -> Result<(), ConfigError> {
        use std::io::Write;

        let text = toml::to_string_pretty(cfg).map_err(|e| ConfigError::Encode(e.to_string()))?;
        let io = |source| ConfigError::Io {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = self.sibling("tmp");
        let mut file = std::fs::File::create(&tmp).map_err(io)?;
        file.write_all(HEADER.as_bytes()).map_err(io)?;
        file.write_all(text.as_bytes()).map_err(io)?;
        file.sync_all().map_err(io)?;
        drop(file);
        std::fs::rename(&tmp, &self.path).map_err(io)
    }

    fn sibling(&self, ext: &str) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(".");
        name.push(ext);
        self.path.with_file_name(name)
    }
}

const HEADER: &str = "# Audio Ninja daemon setup. The daemon rewrites this file when the setup\n\
                      # changes; edit it only while the daemon is stopped.\n\n";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processing::{DrcSetting, LoudnessSetting};

    fn sample() -> DaemonConfig {
        DaemonConfig {
            default_sink: Some("cpal:hdmi:CARD=PCH,DEV=0".into()),
            processing: ProcessingConfig {
                loudness: Some(LoudnessSetting::Custom { lufs: -18.0 }),
                drc: Some(DrcSetting::Music),
                headroom_db: 2.0,
                binaural: true,
                volume_db: -12.5,
            },
            layout: SpeakerLayout::from_preset("5.1"),
            routes: vec![Route {
                speaker_id: "FL".into(),
                sink_id: "null:8".into(),
                channel: 0,
                trim_db: -3.5,
                delay_ms: 1.25,
                peq: vec![audio_ninja::dsp::PeqBand {
                    freq_hz: 63.0,
                    gain_db: -6.5,
                    q: 4.0,
                }],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn test_loads_a_config_from_before_http_streams() {
        // Written by the daemon before HTTP streams and zones existed.
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        std::fs::write(
            store.path(),
            "version = 1\ndefault_sink = \"null\"\n\n[[routes]]\nspeaker_id = \"FL\"\nsink_id = \"null\"\nchannel = 0\n",
        )
        .unwrap();
        let cfg = store.load().unwrap().unwrap();
        assert_eq!(cfg.default_sink.as_deref(), Some("null"));
        assert_eq!(cfg.routes.len(), 1);
        assert!(cfg.http_streams.is_empty());
        assert!(cfg.zones.is_empty());
    }

    #[test]
    fn test_http_streams_and_zones_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        let cfg = DaemonConfig {
            http_streams: vec![HttpStreamConfig {
                name: "kitchen".into(),
                buffer_ms: 1500,
            }],
            zones: vec!["http:kitchen".into()],
            // Zones (a plain array) after routes (tables) must still be valid TOML.
            ..sample()
        };
        store.save(&cfg).unwrap();
        assert_eq!(store.load().unwrap().unwrap(), cfg);
        std::fs::write(store.path(), "[[http_streams]]\nname = \"x\"\n").unwrap();
        assert_eq!(
            store.load().unwrap().unwrap().http_streams[0].buffer_ms,
            audio_ninja::sink::http_stream::DEFAULT_BUFFER_MS
        );
    }

    #[test]
    fn test_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("sub/daemon.toml"));
        assert!(store.load().unwrap().is_none());
        let cfg = sample();
        store.save(&cfg).unwrap();
        assert_eq!(store.load().unwrap(), Some(cfg));
        assert!(!dir.path().join("sub/daemon.toml.tmp").exists());
    }

    #[test]
    fn test_empty_file_is_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        std::fs::write(store.path(), "").unwrap();
        assert_eq!(store.load().unwrap(), Some(DaemonConfig::default()));
    }

    #[test]
    fn test_invalid_file_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        std::fs::write(store.path(), "routes = 5\n").unwrap();
        let err = store.load().unwrap_err();
        assert!(matches!(err, ConfigError::Invalid { .. }), "{err}");
        assert!(!store.path().exists());
        let kept = std::fs::read_to_string(dir.path().join("daemon.toml.invalid")).unwrap();
        assert_eq!(kept, "routes = 5\n");
    }

    #[test]
    fn test_newer_version_is_refused_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        std::fs::write(store.path(), "version = 99\n").unwrap();
        assert!(matches!(
            store.load(),
            Err(ConfigError::TooNew { version: 99, .. })
        ));
        assert!(store.path().exists());
    }
}
