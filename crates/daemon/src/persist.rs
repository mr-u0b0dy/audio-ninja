// SPDX-License-Identifier: Apache-2.0

//! The daemon's setup on disk: layout, default sink, routes, processing and
//! how the API is reached.
//!
//! The file holds the setup as the user chose it. A section that cannot be
//! applied at startup (say, routes to a device that is unplugged) stays in
//! the file, so it comes back with the device.

use std::path::{Path, PathBuf};

use audio_ninja::bass::BassSettings;
use audio_ninja::router::Route;
use audio_ninja::sink::cast::{DeviceSettings, RememberedDevice};
use audio_ninja::sink::dlna::{RememberedRenderer, RendererSettings};
use audio_ninja::sink::http_stream::StreamFormat;
use audio_ninja::sink::SinkCodec;
use audio_ninja::SpeakerLayout;
use serde::{Deserialize, Serialize};

use crate::anti_noise::AntiNoiseConfig;
use crate::auracast::AuracastConfig;
pub use crate::inputs::InputConfig;
pub use crate::layouts::SavedLayout;
pub use crate::library::LibraryConfig;
pub use crate::mqtt::MqttConfig;
pub use crate::outputs::LocalOutputConfig;
use crate::processing::ProcessingConfig;
pub use crate::queue::QueueConfig;
pub use crate::receivers::ReceiversConfig;
use crate::room_noise::RoomNoiseConfig;
pub use crate::seats::SeatsConfig;
pub use crate::updates::UpdatesConfig;

/// Version of the file format. History:
/// - 1: layout, default sink, routes, processing.
/// - 2: adds the `[api]` section (bind address, port, loopback token rule).
///   A version 1 file reads as version 2 with the `[api]` defaults.
/// - 3: layout model v2. Each layout speaker has an id, name, optional
///   ITU-R BS.2051 label, kind and an azimuth/elevation/distance position;
///   the layout records `based_on`. Older speakers (`role` and a Cartesian
///   `position`) are converted on reading, keeping their ids, so routes are
///   unchanged.
pub const CONFIG_VERSION: u32 = 3;

/// How the HTTP API is reached. Command-line flags win over these.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiConfig {
    /// Address to listen on; `None` means `127.0.0.1` (this computer only).
    /// Any other address turns on remote access, which needs the API token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind: Option<String>,
    /// Port to listen on; `None` means 8080.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Ask for the token from this computer too (needed behind a reverse
    /// proxy on the same machine, which makes every request look local).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub require_token_for_loopback: bool,
}

impl ApiConfig {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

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
    /// Bass management; files without it load with every speaker large and
    /// the LFE 10 dB up.
    #[serde(skip_serializing_if = "BassSettings::is_default")]
    pub bass: BassSettings,
    /// How the API is reached (version 2).
    #[serde(skip_serializing_if = "ApiConfig::is_default")]
    pub api: ApiConfig,
    /// HTTP audio streams (`http:<name>` sinks); files without it load
    /// as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub http_streams: Vec<HttpStreamConfig>,
    /// Stereo-zone sinks playing a downmix of the whole layout.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<String>,
    /// The play queue; files without it load with an empty queue.
    #[serde(skip_serializing_if = "QueueConfig::is_empty")]
    pub queue: QueueConfig,
    /// DLNA renderers in use or with settings, so that saved zones work
    /// before they are found again; files without it load as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dlna: Vec<DlnaRendererConfig>,
    /// Google Cast devices in use or with settings, likewise; files without
    /// it load as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cast: Vec<CastDeviceConfig>,
    /// What phones and apps can send audio to; files without it load with
    /// every receiver off.
    #[serde(skip_serializing_if = "ReceiversConfig::is_default")]
    pub receivers: ReceiversConfig,
    /// Network speakers and Snapcast clients sent something other than PCM;
    /// files without it load as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub codecs: Vec<SinkCodecConfig>,
    /// How outputs of this computer are used (Bluetooth, stereo zone, one
    /// speaker), where that was chosen; files without it load as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<LocalOutputConfig>,
    /// Inputs that background noise is taken out of; files without it load as
    /// none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<InputConfig>,
    /// Playing louder while the room is noisy; files without it load with it
    /// off.
    #[serde(skip_serializing_if = "RoomNoiseConfig::is_default")]
    pub room_noise: RoomNoiseConfig,
    /// The microphone for less of a hum at the seat; files without it load
    /// with the system's. Whether that is on isn't kept.
    #[serde(skip_serializing_if = "AntiNoiseConfig::is_default")]
    pub anti_noise: AntiNoiseConfig,
    /// The saved layout that `layout` is a copy of, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_layout: Option<String>,
    /// Named layouts to switch between; files without them load as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saved_layouts: Vec<SavedLayout>,
    /// Where the listener sits, and named seats; files without it load at the
    /// main seat.
    #[serde(skip_serializing_if = "SeatsConfig::is_default")]
    pub seats: SeatsConfig,
    /// Music folders and upload limits; files without it load with no
    /// folders and the default limits.
    #[serde(skip_serializing_if = "LibraryConfig::is_default")]
    pub library: LibraryConfig,
    /// The Auracast broadcast; files without it load with it off. Its code is not
    /// here but in a file of its own.
    #[serde(skip_serializing_if = "AuracastConfig::is_default")]
    pub auracast: AuracastConfig,
    /// The MQTT broker for Home Assistant; files without it load with none,
    /// which is off. The password is not here but in a file of its own.
    #[serde(skip_serializing_if = "MqttConfig::is_default")]
    pub mqtt: MqttConfig,
    /// Looking for a newer version; files without it load with that on.
    #[serde(skip_serializing_if = "UpdatesConfig::is_default")]
    pub updates: UpdatesConfig,
}

impl DaemonConfig {
    /// Record the codec chosen for a sink. PCM, the default, is not stored.
    pub fn set_sink_codec(&mut self, sink_id: &str, codec: SinkCodec) {
        self.codecs.retain(|c| c.sink_id != sink_id);
        if codec != SinkCodec::default() {
            self.codecs.push(SinkCodecConfig {
                sink_id: sink_id.to_string(),
                codec: codec.name().to_string(),
            });
        }
    }
}

/// The codec of one network speaker or Snapcast client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SinkCodecConfig {
    pub sink_id: String,
    /// `flac` or `opus`. Kept as text, so that a codec this version does not
    /// know costs that one setting, not the whole file.
    pub codec: String,
}

/// One remembered DLNA renderer (`dlna:<udn>` sink).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DlnaRendererConfig {
    pub udn: String,
    pub name: String,
    /// Its device description URL.
    pub location: String,
    /// How much the renderer buffers.
    #[serde(default = "default_dlna_buffer_ms")]
    pub buffer_ms: u32,
    /// `flac`, `wav` or `l16`; absent picks from what the renderer lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<StreamFormat>,
}

fn default_dlna_buffer_ms() -> u32 {
    audio_ninja::sink::dlna::DEFAULT_BUFFER_MS
}

impl From<&DlnaRendererConfig> for RememberedRenderer {
    fn from(c: &DlnaRendererConfig) -> Self {
        RememberedRenderer {
            udn: c.udn.clone(),
            name: c.name.clone(),
            location: c.location.clone(),
            settings: RendererSettings {
                buffer_ms: c.buffer_ms,
                format: c.format,
            },
        }
    }
}

impl From<RememberedRenderer> for DlnaRendererConfig {
    fn from(r: RememberedRenderer) -> Self {
        DlnaRendererConfig {
            udn: r.udn,
            name: r.name,
            location: r.location,
            buffer_ms: r.settings.buffer_ms,
            format: r.settings.format,
        }
    }
}

/// One remembered Google Cast device or speaker group (`cast:<id>` sink).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CastDeviceConfig {
    pub id: String,
    pub name: String,
    /// Where it was last found, `192.168.1.20:8009`. Kept as text, so that a
    /// bad one costs this device, not the whole file.
    pub address: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    /// How much the device buffers.
    #[serde(default = "default_cast_buffer_ms")]
    pub buffer_ms: u32,
    /// `wav` or `flac`; absent is WAV.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<StreamFormat>,
}

fn default_cast_buffer_ms() -> u32 {
    audio_ninja::sink::cast::DEFAULT_BUFFER_MS
}

impl TryFrom<&CastDeviceConfig> for RememberedDevice {
    type Error = String;

    fn try_from(c: &CastDeviceConfig) -> Result<Self, String> {
        Ok(RememberedDevice {
            id: c.id.clone(),
            name: c.name.clone(),
            address: c
                .address
                .parse()
                .map_err(|_| format!("bad address {:?}", c.address))?,
            group: c.group,
            settings: DeviceSettings {
                buffer_ms: c.buffer_ms,
                format: c.format,
            },
        })
    }
}

impl From<RememberedDevice> for CastDeviceConfig {
    fn from(d: RememberedDevice) -> Self {
        CastDeviceConfig {
            id: d.id,
            name: d.name,
            address: d.address.to_string(),
            group: d.group,
            buffer_ms: d.settings.buffer_ms,
            format: d.settings.format,
        }
    }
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

impl DaemonConfig {
    /// Where no setup is saved, or none that can be read.
    pub fn for_new_setup() -> Self {
        Self {
            processing: ProcessingConfig::for_new_setup(),
            ..Self::default()
        }
    }
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            default_sink: None,
            processing: ProcessingConfig::default(),
            layout: None,
            routes: Vec::new(),
            bass: BassSettings::default(),
            api: ApiConfig::default(),
            http_streams: Vec::new(),
            zones: Vec::new(),
            queue: QueueConfig::default(),
            dlna: Vec::new(),
            cast: Vec::new(),
            receivers: ReceiversConfig::default(),
            codecs: Vec::new(),
            outputs: Vec::new(),
            inputs: Vec::new(),
            room_noise: RoomNoiseConfig::default(),
            anti_noise: AntiNoiseConfig::default(),
            auracast: AuracastConfig::default(),
            active_layout: None,
            saved_layouts: Vec::new(),
            seats: SeatsConfig::default(),
            library: LibraryConfig::default(),
            mqtt: MqttConfig::default(),
            updates: UpdatesConfig::default(),
        }
    }
}

/// Bring a file written by an older version up to [`CONFIG_VERSION`]. The
/// file on disk changes the next time the setup is saved.
fn migrate(mut cfg: DaemonConfig) -> DaemonConfig {
    // 1 -> 2: `[api]` is new; its defaults (loopback only) are what version 1
    // daemons did, so nothing else changes.
    // 2 -> 3: the speakers themselves were converted while reading (see
    // `SpeakerDescriptor`). A layout named after a preset came from it.
    if cfg.version < 3 {
        if let Some(layout) = cfg.layout.as_mut() {
            if layout.based_on.is_none() && SpeakerLayout::from_preset(&layout.name).is_some() {
                layout.based_on = Some(layout.name.clone());
            }
        }
    }
    if cfg.version < CONFIG_VERSION {
        cfg.version = CONFIG_VERSION;
    }
    cfg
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
            Ok(cfg) => Ok(Some(migrate(cfg))),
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
                ..Default::default()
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
    fn test_receivers_are_off_in_older_files_and_round_trip() {
        use crate::receivers::ReceiverConfig;
        use audio_ninja::receiver::TakeoverPolicy;

        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        // Version 3 before receivers existed.
        std::fs::write(
            store.path(),
            "version = 3\nzones = [\"http:kitchen\"]\n\n[processing]\nvolume_db = -6.0\n",
        )
        .unwrap();
        let mut cfg = store.load().unwrap().unwrap();
        assert!(cfg.receivers.is_default());
        assert!(!cfg.receivers.get("dlna").enabled);
        assert_eq!(cfg.zones, ["http:kitchen"]);

        // Nothing is written until a receiver is set up.
        store.save(&cfg).unwrap();
        assert!(!std::fs::read_to_string(store.path())
            .unwrap()
            .contains("receivers"));

        cfg.receivers.policy = TakeoverPolicy::KeepPlaying;
        cfg.receivers.each.insert(
            "dlna".into(),
            ReceiverConfig {
                enabled: true,
                name: Some("Living room".into()),
                port: Some(5000),
                identity: Some("abc".into()),
                ..Default::default()
            },
        );
        // Before the Snapcast and Sendspin receivers, there was no `server`,
        // and before pairing no `unpaired_access`.
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("server"), "{text}");
        assert!(!text.contains("unpaired"), "{text}");
        for (id, server, last_server) in [
            ("snapcast", Some("music.local:1704"), None),
            ("sendspin", None, Some("uYfD")),
        ] {
            cfg.receivers.each.insert(
                id.into(),
                ReceiverConfig {
                    server: server.map(Into::into),
                    last_server: last_server.map(Into::into),
                    unpaired_access: last_server.map(|_| false),
                    ..Default::default()
                },
            );
        }
        store.save(&cfg).unwrap();
        assert_eq!(store.load().unwrap().unwrap().receivers, cfg.receivers);
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[receivers.dlna]"), "{text}");
    }

    #[test]
    fn test_mqtt_is_off_in_older_files_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        // Written by the daemon with receivers, before MQTT.
        std::fs::write(
            store.path(),
            "version = 3\n\n[processing]\nvolume_db = -6.0\n\n[receivers]\npolicy = \"last_wins\"\n\n[receivers.dlna]\nenabled = true\n",
        )
        .unwrap();
        let mut cfg = store.load().unwrap().unwrap();
        assert_eq!(cfg.mqtt.broker, None);
        assert!(cfg.receivers.get("dlna").enabled);
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("mqtt"), "{text}");

        cfg.mqtt = MqttConfig {
            broker: Some("homeassistant.local".into()),
            username: Some("audio".into()),
            identity: Some("0123".into()),
            ..Default::default()
        };
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[mqtt]"), "{text}");
        assert_eq!(store.load().unwrap().unwrap(), cfg);
    }

    #[test]
    fn test_older_files_look_for_updates_and_turning_it_off_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        // Written by the daemon with MQTT, before it looked for updates.
        std::fs::write(
            store.path(),
            "version = 3\n\n[processing]\nvolume_db = -6.0\n\n[mqtt]\nbroker = \"ha.local\"\n",
        )
        .unwrap();
        let mut cfg = store.load().unwrap().unwrap();
        assert!(cfg.updates.automatic);
        assert_eq!(cfg.mqtt.broker.as_deref(), Some("ha.local"));
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("updates"), "{text}");

        cfg.updates.automatic = false;
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[updates]\nautomatic = false"), "{text}");
        assert_eq!(store.load().unwrap().unwrap(), cfg);
    }

    #[test]
    fn test_local_outputs_round_trip_and_older_files_have_none() {
        use audio_ninja::sink::{OutputSettings, OutputUse};
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        // Written by the daemon before outputs could be used in other ways.
        let old = "version = 3\ndefault_sink = \"cpal:default\"\n\n[[codecs]]\nsink_id = \"rtp:a\"\ncodec = \"opus\"\n";
        std::fs::write(store.path(), old).unwrap();
        let mut cfg = store.load().unwrap().unwrap();
        assert!(cfg.outputs.is_empty());
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("outputs"), "{text}");

        let chosen = OutputSettings {
            bluetooth: Some(true),
            use_as: Some(OutputUse::OneSpeaker),
            latency_ms: Some(180),
        };
        cfg.set_local_output("cpal:JBL Flip", chosen);
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[[outputs]]"), "{text}");
        assert!(text.contains("use_as = \"one_speaker\""), "{text}");
        assert_eq!(store.load().unwrap().unwrap(), cfg);
        cfg.set_local_output("cpal:JBL Flip", OutputSettings::default());
        assert!(cfg.outputs.is_empty(), "nothing chosen is not stored");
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
    fn test_loads_a_config_from_before_dlna() {
        // Written by the daemon with streams and zones, before DLNA.
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        std::fs::write(
            store.path(),
            "version = 2\nzones = [\"http:kitchen\"]\n\n[[http_streams]]\nname = \"kitchen\"\nbuffer_ms = 1000\n",
        )
        .unwrap();
        let cfg = store.load().unwrap().unwrap();
        assert_eq!(cfg.zones, ["http:kitchen"]);
        assert!(cfg.dlna.is_empty());
    }

    #[test]
    fn test_sink_codecs_round_trip_and_older_files_have_none() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        // Written by the daemon before codecs could be chosen.
        std::fs::write(
            store.path(),
            "version = 3\n\n[[routes]]\nspeaker_id = \"SL\"\nsink_id = \"rtp:left\"\nchannel = 0\n",
        )
        .unwrap();
        let mut cfg = store.load().unwrap().unwrap();
        assert!(cfg.codecs.is_empty());
        cfg.set_sink_codec("rtp:left", SinkCodec::Opus);
        cfg.set_sink_codec("snapcast:pi", SinkCodec::Opus);
        cfg.set_sink_codec("snapcast:pi", SinkCodec::Flac);
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[[codecs]]"), "{text}");
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(loaded, cfg);
        assert_eq!(loaded.codecs.len(), 2);
        cfg.set_sink_codec("rtp:left", SinkCodec::Pcm);
        assert_eq!(cfg.codecs.len(), 1, "PCM is the default");
    }

    #[test]
    fn test_bass_round_trips_and_older_files_have_the_defaults() {
        use audio_ninja::bass::{SpeakerBass, SpeakerSize};
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        // Written by a version 3 daemon before bass management.
        std::fs::write(
            store.path(),
            "version = 3\nzones = [\"http:kitchen\"]\n\n[processing]\nvolume_db = -6.0\n",
        )
        .unwrap();
        let mut cfg = store.load().unwrap().unwrap();
        assert_eq!(cfg.bass, BassSettings::default());
        assert_eq!(cfg.bass.lfe_gain_db, 10.0);
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("[bass"), "{text}");

        cfg.bass.lfe_gain_db = 0.0;
        cfg.bass.set_speaker(SpeakerBass {
            speaker_id: "SL".into(),
            size: SpeakerSize::Small,
            crossover_hz: 100.0,
        });
        store.save(&cfg).unwrap();
        assert_eq!(store.load().unwrap().unwrap(), cfg);
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[[bass.speakers]]"), "{text}");
    }

    #[test]
    fn test_loads_a_config_from_before_cast() {
        // Written by the daemon with DLNA renderers, before Google Cast.
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        std::fs::write(
            store.path(),
            "version = 3\nzones = [\"dlna:x\"]\n\n[[dlna]]\nudn = \"x\"\nname = \"X\"\n\
location = \"http://h/d.xml\"\nbuffer_ms = 1500\n",
        )
        .unwrap();
        let cfg = store.load().unwrap().unwrap();
        assert_eq!(cfg.zones, ["dlna:x"]);
        assert_eq!(cfg.dlna.len(), 1);
        assert!(cfg.cast.is_empty());
    }

    #[test]
    fn test_cast_devices_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        let cfg = DaemonConfig {
            zones: vec!["cast:g".into()],
            cast: vec![
                CastDeviceConfig {
                    id: "g".into(),
                    name: "Downstairs".into(),
                    address: "192.168.1.20:42123".into(),
                    group: true,
                    buffer_ms: 5000,
                    format: Some(StreamFormat::Flac),
                },
                CastDeviceConfig {
                    id: "d".into(),
                    name: "Den".into(),
                    address: "[2001:db8::5]:8009".into(),
                    group: false,
                    buffer_ms: 0,
                    format: None,
                },
            ],
            ..DaemonConfig::default()
        };
        store.save(&cfg).unwrap();
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(loaded.cast, cfg.cast);
        let d = RememberedDevice::try_from(&loaded.cast[0]).unwrap();
        assert_eq!(CastDeviceConfig::from(d), loaded.cast[0]);

        // Only what is needed to reach it has to be there.
        std::fs::write(
            store.path(),
            "[[cast]]\nid = \"d\"\nname = \"Den\"\naddress = \"192.168.1.20:8009\"\n",
        )
        .unwrap();
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.cast[0].buffer_ms,
            audio_ninja::sink::cast::DEFAULT_BUFFER_MS
        );
        assert_eq!((loaded.cast[0].group, loaded.cast[0].format), (false, None));
        let mut bad = loaded.cast[0].clone();
        bad.address = "kitchen".into();
        assert!(RememberedDevice::try_from(&bad).is_err());
    }

    #[test]
    fn test_dlna_renderers_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        let cfg = DaemonConfig {
            zones: vec!["dlna:RINCON_1".into()],
            dlna: vec![
                DlnaRendererConfig {
                    udn: "RINCON_1".into(),
                    name: "Kitchen".into(),
                    location: "http://10.0.0.5:1400/xml/device_description.xml".into(),
                    buffer_ms: 2500,
                    format: Some(StreamFormat::Flac),
                },
                DlnaRendererConfig {
                    udn: "abc".into(),
                    name: "Den".into(),
                    location: "http://10.0.0.6/d.xml".into(),
                    buffer_ms: 2000,
                    format: None,
                },
            ],
            ..sample()
        };
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("format = \"flac\""), "{text}");
        assert_eq!(store.load().unwrap().unwrap(), cfg);
        std::fs::write(
            store.path(),
            "[[dlna]]\nudn = \"x\"\nname = \"X\"\nlocation = \"http://h/d.xml\"\n",
        )
        .unwrap();
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.dlna[0].buffer_ms,
            audio_ninja::sink::dlna::DEFAULT_BUFFER_MS
        );
        assert_eq!(loaded.dlna[0].format, None);
        let r = RememberedRenderer::from(&loaded.dlna[0]);
        assert_eq!(DlnaRendererConfig::from(r), loaded.dlna[0]);
    }

    #[test]
    fn test_loads_a_config_from_before_saved_layouts() {
        // Written by a version 3 daemon before saved layouts existed.
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        std::fs::write(
            store.path(),
            "version = 3\n\n[layout]\nname = \"Den\"\n\n[[layout.speakers]]\nid = \"left\"\nname = \"Left\"\nkind = \"full_range\"\nazimuth = -30.0\nelevation = 0.0\ndistance = 2.0\nmax_spl_db = 110.0\nlatency = 0.0\n\n[[routes]]\nspeaker_id = \"left\"\nsink_id = \"null\"\nchannel = 0\n",
        )
        .unwrap();
        let cfg = store.load().unwrap().unwrap();
        assert_eq!(cfg.layout.as_ref().unwrap().name, "Den");
        assert_eq!(cfg.routes.len(), 1);
        assert_eq!(cfg.active_layout, None);
        assert!(cfg.saved_layouts.is_empty());
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("saved_layouts"), "{text}");
    }

    #[test]
    fn test_saved_layouts_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        let cfg = DaemonConfig {
            active_layout: Some("sofa".into()),
            saved_layouts: vec![
                SavedLayout {
                    id: "sofa".into(),
                    layout: SpeakerLayout::from_preset("5.1").unwrap(),
                    routes: sample().routes,
                },
                SavedLayout {
                    id: "desk".into(),
                    layout: SpeakerLayout::stereo(),
                    routes: Vec::new(),
                },
            ],
            zones: vec!["http:kitchen".into()],
            ..sample()
        };
        store.save(&cfg).unwrap();
        assert_eq!(store.load().unwrap().unwrap(), cfg);
    }

    #[test]
    fn test_library_round_trips_and_older_files_have_none() {
        use crate::library::{LibraryFolder, UploadSettings};
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"));
        // Written by a version 3 daemon before the library existed.
        std::fs::write(
            store.path(),
            "version = 3\n\n[[queue.items]]\nid = \"a\"\nfile = \"/music/a.flac\"\n",
        )
        .unwrap();
        let mut cfg = store.load().unwrap().unwrap();
        assert!(cfg.library.is_default());
        assert_eq!(cfg.queue.items[0].library, None);
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("library"), "{text}");

        cfg.library = LibraryConfig {
            folders: vec![LibraryFolder {
                id: "music".into(),
                name: "Music".into(),
                path: "/srv/music".into(),
            }],
            uploads: UploadSettings {
                keep_days: 0,
                ..Default::default()
            },
        };
        store.save(&cfg).unwrap();
        assert_eq!(store.load().unwrap().unwrap(), cfg);

        // By hand, only the path is needed.
        std::fs::write(
            store.path(),
            "[[library.folders]]\npath = \"/srv/music\"\n\n[library.uploads]\nenabled = false\n",
        )
        .unwrap();
        let library = store.load().unwrap().unwrap().library;
        assert_eq!(library.folders[0].path, "/srv/music");
        assert!(!library.uploads.enabled);
        assert_eq!(library.uploads.keep_days, 30);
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

    /// [`sample`] without its layout, exactly as a version 1 daemon saved it
    /// (before `[api]`).
    const V1_FILE: &str = r#"# Audio Ninja daemon setup. The daemon rewrites this file when the setup
# changes; edit it only while the daemon is stopped.

version = 1
default_sink = "cpal:hdmi:CARD=PCH,DEV=0"

[processing]
drc = "music"
headroom_db = 2.0
binaural = true
volume_db = -12.5

[processing.loudness.custom]
lufs = -18.0

[[routes]]
speaker_id = "FL"
sink_id = "null:8"
channel = 0
trim_db = -3.5
delay_ms = 1.25

[[routes.peq]]
freq_hz = 63.0
gain_db = -6.5
q = 4.0
"#;

    #[test]
    fn test_version_1_file_loads_as_current() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        std::fs::write(store.path(), V1_FILE).unwrap();
        let cfg = store.load().unwrap().unwrap();
        let expected = DaemonConfig {
            layout: None,
            ..sample()
        };
        assert_eq!(cfg.version, CONFIG_VERSION);
        assert_eq!(cfg.api, ApiConfig::default());
        assert_eq!(cfg, expected);
        // The file is untouched until the next save, which writes the new
        // version (and no `[api]` while it holds the defaults).
        assert_eq!(std::fs::read_to_string(store.path()).unwrap(), V1_FILE);
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(
            text.contains(&format!("version = {CONFIG_VERSION}")),
            "{text}"
        );
        assert!(!text.contains("[api]"), "{text}");
        assert_eq!(store.load().unwrap(), Some(expected));
    }

    #[test]
    fn test_api_section_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("daemon.toml"));
        let cfg = DaemonConfig {
            api: ApiConfig {
                bind: Some("0.0.0.0".into()),
                port: Some(9090),
                require_token_for_loopback: true,
            },
            ..sample()
        };
        store.save(&cfg).unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[api]"), "{text}");
        assert_eq!(store.load().unwrap(), Some(cfg));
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
