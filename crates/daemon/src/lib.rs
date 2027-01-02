// SPDX-License-Identifier: Apache-2.0

//! Audio Ninja Daemon Library
//!
//! This provides the API and engine state for testing.

pub mod anti_noise;
pub mod api;
pub mod audio_engine;
pub mod auracast;
pub mod auth;
pub mod bass;
pub mod batteries;
pub mod calibrate;
pub mod cast;
pub mod dlna;
pub mod ears;
pub mod engine;
pub mod events;
pub mod inputs;
pub mod layouts;
pub mod library;
pub mod mqtt;
pub mod netstream;
pub mod now_playing;
pub mod origin_guard;
pub mod outputs;
pub mod pairing;
pub mod persist;
pub mod phone_mic;
pub mod placement;
pub mod playlist;
pub mod processing;
pub mod queue;
pub mod receivers;
pub mod room_noise;
pub mod saved_playlists;
pub mod seats;
pub mod sendspin_players;
pub mod simulated_mic;
pub mod speakers;
pub mod streams;
pub mod ui;
pub mod updates;

pub use audio_engine::OutputKind;
pub use engine::EngineState;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::RwLock;
use tracing::{info, warn};

use persist::{ConfigError, ConfigStore, DaemonConfig};

#[derive(Clone)]
pub struct AppState {
    pub engine: Arc<RwLock<EngineState>>,
    pub started_at: Instant,
    /// The setup file; `None` when nothing is persisted.
    pub config: Option<Arc<ConfigHandle>>,
    pub calibration: Arc<calibrate::CalibrationService>,
    /// The phones that offer their microphone for that.
    pub phones: Arc<phone_mic::PhoneMics>,
    /// Where the speakers stand (`/api/v1/placement`).
    pub placement: Arc<placement::PlacementService>,
    /// Live events for `GET /api/v1/events`.
    pub events: Arc<events::EventHub>,
    /// The play queue (`/api/v1/queue`).
    pub queue: Arc<queue::PlayQueue>,
    /// The saved playlists (`/api/v1/playlists`).
    pub playlists: Arc<saved_playlists::PlaylistService>,
    /// The ears that were loaded for headphones (`/api/v1/processing/ears`).
    pub ears: Arc<ears::EarsService>,
    /// What phones and apps send audio to (`/api/v1/receivers`).
    pub receivers: Arc<receivers::ReceiverHub>,
    /// Playing louder while the room is noisy (`/api/v1/room-noise`).
    pub room_noise: Arc<room_noise::RoomNoiseService>,
    /// Less of a hum at the seat (`/api/v1/anti-noise`).
    pub anti_noise: Arc<anti_noise::AntiNoiseService>,
    /// The saved layouts (`/api/v1/layouts`).
    pub layouts: Arc<layouts::LayoutService>,
    /// Where the listener sits (`/api/v1/seats`).
    pub seats: Arc<seats::SeatService>,
    /// Music folders and uploads (`/api/v1/library`).
    pub library: Arc<library::Library>,
    /// Home Assistant through an MQTT broker (`/api/v1/mqtt`).
    pub mqtt: Arc<mqtt::MqttService>,
    /// The Auracast broadcast (`/api/v1/auracast`).
    pub auracast: Arc<auracast::AuracastService>,
    /// Whether a newer version is out (`/api/v1/updates`).
    pub updates: Arc<updates::UpdateService>,
}

/// The setup as the user chose it, and the file it is kept in.
pub struct ConfigHandle {
    store: ConfigStore,
    desired: Mutex<DaemonConfig>,
    /// Saving is off when the file must not be overwritten (it is newer, or
    /// could not be read).
    writable: bool,
    warnings: Mutex<Vec<String>>,
}

/// What `GET /config` shows.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ConfigView {
    pub path: String,
    pub persistent: bool,
    pub config: DaemonConfig,
    pub warnings: Vec<String>,
}

impl ConfigHandle {
    fn warn(&self, message: String) {
        warn!("{message}");
        if let Ok(mut w) = self.warnings.lock() {
            w.push(message);
        }
    }

    fn desired(&self) -> DaemonConfig {
        self.desired.lock().map(|d| d.clone()).unwrap_or_default()
    }
}

impl AppState {
    /// Create the shared state with an audio engine using `output`. Nothing
    /// is read from or written to disk.
    pub fn new(output: OutputKind) -> Self {
        let phones = Arc::<phone_mic::PhoneMics>::default();
        let recorder = phone_mic::or_phone(phones.clone(), calibrate::system_recorder());
        Self {
            phones,
            engine: Arc::new(RwLock::new(EngineState::with_output(output))),
            started_at: Instant::now(),
            config: None,
            calibration: Arc::new(calibrate::CalibrationService::new(recorder.clone())),
            placement: Arc::new(placement::PlacementService::new(recorder)),
            events: Arc::new(events::EventHub::new()),
            queue: Arc::new(queue::PlayQueue::default()),
            playlists: Arc::default(),
            ears: Arc::default(),
            receivers: Arc::new(receivers::ReceiverHub::new()),
            room_noise: Arc::new(room_noise::RoomNoiseService::new(
                room_noise::system_microphone(),
            )),
            anti_noise: Arc::new(anti_noise::AntiNoiseService::new(
                room_noise::system_microphone(),
            )),
            layouts: Arc::new(layouts::LayoutService::default()),
            seats: Arc::default(),
            library: Arc::new(library::Library::new(None)),
            mqtt: Arc::default(),
            auracast: Arc::default(),
            updates: Arc::default(),
        }
    }

    /// Record calibration sweeps with `recorder` instead of the system's
    /// input devices.
    pub fn with_recorder(mut self, recorder: calibrate::RecorderFactory) -> Self {
        self.calibration = Arc::new(calibrate::CalibrationService::new(recorder.clone()));
        self.placement = Arc::new(placement::PlacementService::new(recorder));
        self
    }

    /// Listen to the room, for its noise or a hum, with `microphones` instead of the system's
    /// input devices.
    pub fn with_microphones(mut self, microphones: room_noise::MicrophoneFactory) -> Self {
        self.room_noise = Arc::new(room_noise::RoomNoiseService::new(microphones.clone()));
        self.anti_noise = Arc::new(anti_noise::AntiNoiseService::new(microphones));
        self
    }

    /// A microphone measures speakers: the calibration, or where they stand.
    pub fn measuring(&self) -> bool {
        self.calibration.status().running || self.placement.running()
    }

    /// Like [`AppState::new`], keeping the setup in `store`. Call
    /// [`AppState::restore`] to apply what the file holds.
    pub fn with_config(output: OutputKind, store: ConfigStore) -> Self {
        let mut warnings = Vec::new();
        let (desired, writable) = match store.load() {
            Ok(Some(cfg)) => (cfg, true),
            Ok(None) => (DaemonConfig::for_new_setup(), true),
            Err(e @ ConfigError::Invalid { .. }) => {
                warnings.push(e.to_string());
                (DaemonConfig::for_new_setup(), true)
            }
            Err(e) => {
                warnings.push(format!("{e}; changes will not be saved"));
                (DaemonConfig::for_new_setup(), false)
            }
        };
        for w in &warnings {
            warn!("{w}");
        }
        let uploads = library::uploads_dir_for(store.path());
        Self {
            library: Arc::new(library::Library::new(uploads)),
            ears: Arc::new(ears::EarsService::saved_with(store.path())),
            playlists: Arc::new(saved_playlists::PlaylistService::saved_with(store.path())),
            mqtt: Arc::new(mqtt::MqttService::saved_with(store.path())),
            auracast: Arc::new(auracast::AuracastService::saved_with(store.path())),
            config: Some(Arc::new(ConfigHandle {
                store,
                desired: Mutex::new(desired),
                writable,
                warnings: Mutex::new(warnings),
            })),
            ..Self::new(output)
        }
    }

    /// Apply the stored setup to the engine. A section that cannot be
    /// applied is reported and kept in the file.
    pub async fn restore(&self) {
        let Some(handle) = self.config.clone() else {
            return;
        };
        let cfg = handle.desired();
        info!("Restoring setup from {}", handle.store.path().display());
        let audio = self.engine.read().await.audio();

        if let Err(e) = self.ears.restore() {
            handle.warn(e);
        }
        audio.set_own_ears(self.ears.own());
        let mut processing = cfg.processing.clone();
        if processing.ears == ears::EarsSetting::Own && self.ears.own().is_none() {
            handle.warn("your own ears are not there; playing with the ones included".into());
            processing.ears = ears::EarsSetting::Measured;
        }
        match processing.validate() {
            Ok(()) => audio.set_processing(processing),
            Err(e) => handle.warn(format!("stored processing settings ignored: {e}")),
        }

        match cfg.bass.validate() {
            Ok(()) => {
                let (a, bass) = (audio.clone(), cfg.bass.clone());
                if let Err(e) = run_blocking(move || a.set_bass(bass)).await {
                    handle.warn(format!("stored bass management not applied: {e}"));
                }
            }
            Err(e) => handle.warn(format!("stored bass management ignored: {e}")),
        }

        self.updates.restore(&cfg.updates);
        self.layouts.restore(&cfg);
        if let Some(layout) = cfg.layout.clone() {
            self.engine.write().await.set_layout(layout.clone());
            let a = audio.clone();
            if let Err(e) = run_blocking(move || a.apply_layout(&layout)).await {
                handle.warn(format!("stored layout not applied to the engine: {e}"));
            }
        }

        for w in seats::restore(self, &cfg.seats).await {
            handle.warn(w);
        }

        // Before anything opens an output.
        for w in outputs::restore(&cfg.outputs) {
            handle.warn(w);
        }

        if let Some(id) = cfg.default_sink.clone() {
            let a = audio.clone();
            let sink = id.clone();
            if let Err(e) = run_blocking(move || a.set_default_sink(sink)).await {
                handle.warn(format!(
                    "stored default sink {id} is not available ({e}); kept for next time"
                ));
            }
        }

        for w in restore_codecs(&cfg.codecs) {
            handle.warn(w);
        }

        let stored = cfg.routes.clone();
        let (routes, left_out) =
            tokio::task::spawn_blocking(move || outputs::playable_routes(&stored))
                .await
                .unwrap_or_default();
        for w in left_out {
            handle.warn(w);
        }
        if !routes.is_empty() {
            let a = audio.clone();
            if let Err(e) = run_blocking(move || a.set_routing(routes)).await {
                handle.warn(format!(
                    "stored routing not applied ({e}); playing with auto routing, \
                     the routes are kept for next time"
                ));
            }
        }

        {
            let library = self.library.clone();
            let stored = cfg.library.clone();
            let restored = tokio::task::spawn_blocking(move || library.restore(&stored)).await;
            for w in restored.unwrap_or_default() {
                handle.warn(w);
            }
        }

        // The queue comes back as it was; nothing plays until asked.
        self.queue.restore(&cfg.queue);
        {
            let playlists = self.playlists.clone();
            let restored = tokio::task::spawn_blocking(move || playlists.restore()).await;
            for w in restored.unwrap_or_default() {
                handle.warn(w);
            }
        }

        for w in streams::restore_streams(self, &cfg.http_streams).await {
            handle.warn(w);
        }
        for w in dlna::restore(&cfg.dlna) {
            handle.warn(w);
        }
        for w in cast::restore(&cfg.cast) {
            handle.warn(w);
        }
        for w in self.auracast.restore(&cfg.auracast) {
            handle.warn(w);
        }
        if !cfg.zones.is_empty() {
            let a = audio.clone();
            let zones = cfg.zones.clone();
            if let Err(e) = run_blocking(move || a.set_zones(zones)).await {
                handle.warn(format!(
                    "stored stereo zones not applied ({e}); kept for next time"
                ));
            }
        }
        if let Err(e) = room_noise::restore(self, audio, &cfg.room_noise) {
            handle.warn(format!("stored room noise settings ignored: {e}"));
        }
        self.anti_noise.restore(&cfg.anti_noise);
        // After the queue and the playlists, whose uploads must stay.
        library::start_clean_up(self);
        // Last, so a sender finds the rest of the setup in place.
        for w in self.receivers.restore(self, &cfg.receivers).await {
            handle.warn(w);
        }
        for w in self.mqtt.restore(self, &cfg.mqtt).await {
            handle.warn(w);
        }
    }

    /// Record a change to the setup and save it. Saving problems are
    /// reported, not returned: the change is already live.
    pub async fn remember(&self, change: impl FnOnce(&mut DaemonConfig) + Send + 'static) {
        let Some(handle) = self.config.clone() else {
            self.events.nudge();
            return;
        };
        let result = tokio::task::spawn_blocking(move || {
            let mut desired = handle.desired.lock().map_err(|_| "config lock poisoned")?;
            change(&mut desired);
            if handle.writable {
                // Saved under the lock so writes land in order.
                if let Err(e) = handle.store.save(&desired) {
                    drop(desired);
                    handle.warn(format!("could not save the setup: {e}"));
                }
            }
            Ok::<_, &str>(())
        })
        .await;
        if let Ok(Err(e)) | Err(e) = result.map_err(|_| "config task failed") {
            warn!("{e}");
        }
        self.events.nudge();
    }

    /// The setup file, if there is one.
    pub fn setup_path(&self) -> Option<&std::path::Path> {
        self.config.as_deref().map(|h| h.store.path())
    }

    pub fn config_view(&self) -> Option<ConfigView> {
        let handle = self.config.as_ref()?;
        Some(ConfigView {
            path: handle.store.path().display().to_string(),
            persistent: handle.writable,
            config: handle.desired(),
            warnings: handle
                .warnings
                .lock()
                .map(|w| w.clone())
                .unwrap_or_default(),
        })
    }
}

/// Apply the stored codecs. Those of sinks this daemon does not serve now
/// stay in the file; one that cannot be used is returned as a warning.
fn restore_codecs(codecs: &[persist::SinkCodecConfig]) -> Vec<String> {
    use audio_ninja::sink::{set_codec, SinkCodec, SinkError};
    codecs
        .iter()
        .filter_map(|c| {
            let Some(codec) = SinkCodec::from_name(&c.codec) else {
                return Some(format!(
                    "stored codec {:?} for {} is unknown; it gets PCM",
                    c.codec, c.sink_id
                ));
            };
            match set_codec(&c.sink_id, codec) {
                Ok(_) | Err(SinkError::NotFound(_)) => None,
                Err(e) => Some(format!("stored codec ignored: {e}")),
            }
        })
        .collect()
}

async fn run_blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, audio_engine::ControlError> + Send + 'static,
) -> Result<T, String> {
    match tokio::task::spawn_blocking(f).await {
        Ok(r) => r.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}
