// SPDX-License-Identifier: Apache-2.0

//! Staying easy to hear while the room is noisy.
//!
//! - `GET /api/v1/room-noise`: the settings, and what the room sounds like.
//! - `POST /api/v1/room-noise`: change some of them; the others stay.
//!
//! Off until the user turns it on. Then a thread listens to a microphone
//! while something plays, takes what the speakers play out of what it hears
//! ([`RoomFollower`]), and asks the engine to play louder by as much as what
//! is left calls for. Only levels are worked out; no sound is kept.
//!
//! The microphone is closed while nothing plays, and while a calibration or a
//! speaker search needs it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use audio_ninja::clock::Clock;
use audio_ninja::input::{open_live_input, InputError};
use audio_ninja::live::{LiveInput, LiveRead};
use audio_ninja::room_noise::{Lift, RoomFollower};
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::api::{error_response, ApiError};
use crate::audio_engine::{AudioEngineHandle, PlayState, Playing};
use crate::calibrate::CalibrationService;
use crate::inputs::may_be_noisy;
use crate::placement::PlacementService;
use crate::processing::{DrcSetting, ProcessingConfig};
use crate::AppState;

/// What `most_db` may be.
pub const MOST_DB: std::ops::RangeInclusive<f32> = 3.0..=12.0;
/// The most in Night mode, where others sleep.
pub const NIGHT_MOST_DB: f32 = 3.0;

/// The settings, as they are saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomNoiseConfig {
    pub enabled: bool,
    /// The microphone, by its name; the system's default without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_device: Option<String>,
    /// What gets louder.
    pub lift: Lift,
    /// By how much at most, dB.
    pub most_db: f32,
}

impl Default for RoomNoiseConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            input_device: None,
            lift: Lift::Everything,
            most_db: 6.0,
        }
    }
}

impl RoomNoiseConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        if !MOST_DB.contains(&self.most_db) {
            return Err(format!(
                "most_db must be between {} and {}",
                MOST_DB.start(),
                MOST_DB.end()
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomNoiseState {
    #[default]
    Off,
    /// Nothing plays, so the microphone is closed.
    Waiting,
    /// Finding out how the room carries the music to the microphone.
    Learning,
    Listening,
    /// It can't work now; `problem` says why.
    Unavailable,
}

/// What it does now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RoomNoiseStatus {
    pub state: RoomNoiseState,
    pub problem: Option<String>,
    /// The microphone that is open.
    pub listening_to: Option<String>,
    /// How much louder the noise is than the quietest since it was turned on.
    pub noise_risen_db: Option<f32>,
    /// How far what plays is above the noise, without the boost.
    pub music_above_noise_db: Option<f32>,
    /// How much louder it plays now.
    pub boost_db: f32,
    /// It would be louder, but the volume is all the way up.
    pub at_full_volume: bool,
}

/// Listens to the room.
pub trait Microphone: Send {
    fn name(&self) -> String;
    fn sample_rate(&self) -> u32;
    /// What has come in since the last time.
    fn read(&mut self) -> Result<Vec<f32>, String>;
}

/// Opens an input device by id or name, `None` being the default one.
pub type MicrophoneFactory =
    Arc<dyn Fn(Option<&str>) -> Result<Box<dyn Microphone>, String> + Send + Sync>;

/// Listens with the system's input devices.
pub fn system_microphone() -> MicrophoneFactory {
    Arc::new(|device| {
        let input = open_at_any_rate(device).map_err(|e| e.to_string())?;
        if input.captures().is_some() {
            return Err(format!(
                "{} is what this computer plays, not a microphone",
                input.name()
            ));
        }
        Ok(Box::new(LiveMicrophone(input)) as Box<dyn Microphone>)
    })
}

/// Rates that microphones have; any will do.
const RATES: [u32; 4] = [48_000, 44_100, 16_000, 96_000];

fn open_at_any_rate(device: Option<&str>) -> Result<LiveInput, InputError> {
    let mut refused = None;
    for rate in RATES {
        match open_live_input(device, rate, 0) {
            Err(e @ InputError::InvalidFormat(_)) => refused = Some(e),
            other => return other,
        }
    }
    Err(refused.unwrap_or_else(|| InputError::InvalidFormat("no rate fits".into())))
}

struct LiveMicrophone(LiveInput);

impl Microphone for LiveMicrophone {
    fn name(&self) -> String {
        self.0.name().to_string()
    }

    fn sample_rate(&self) -> u32 {
        self.0.info().sample_rate
    }

    fn read(&mut self) -> Result<Vec<f32>, String> {
        let frames = self.sample_rate() as usize / 200;
        let mut heard = Vec::new();
        // It always counts as if a block were on its way out, so that running
        // empty, as it does here all the time, isn't taken for a fault.
        while let LiveRead::Block(block) = self.0.read_block(frames, frames) {
            let share = 1.0 / block.channels.len().max(1) as f32;
            let channels = &block.channels;
            heard.extend((0..frames).map(|i| channels.iter().map(|c| c[i] * share).sum::<f32>()));
        }
        match self.0.stats().error {
            Some(e) => Err(e),
            None => Ok(heard),
        }
    }
}

/// Settings and status, shared with the thread that listens.
#[derive(Default)]
struct Shared {
    config: Mutex<RoomNoiseConfig>,
    status: Mutex<RoomNoiseStatus>,
    stop: AtomicBool,
}

impl Shared {
    fn config(&self) -> RoomNoiseConfig {
        self.config.lock().map(|c| c.clone()).unwrap_or_default()
    }

    fn set_status(&self, status: RoomNoiseStatus) {
        if let Ok(mut s) = self.status.lock() {
            *s = status;
        }
    }
}

pub struct RoomNoiseService {
    microphones: MicrophoneFactory,
    /// The thread's, while it is on.
    running: Mutex<Option<Arc<Shared>>>,
    config: Mutex<RoomNoiseConfig>,
}

impl RoomNoiseService {
    pub fn new(microphones: MicrophoneFactory) -> Self {
        Self {
            microphones,
            running: Mutex::default(),
            config: Mutex::default(),
        }
    }

    pub fn config(&self) -> RoomNoiseConfig {
        self.config.lock().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn status(&self) -> RoomNoiseStatus {
        let running = self.running.lock();
        let running = running.ok().and_then(|r| r.clone());
        running
            .and_then(|r| r.status.lock().ok().map(|s| s.clone()))
            .unwrap_or_default()
    }

    /// Work with these settings from now on.
    fn apply(&self, state: &AppState, audio: AudioEngineHandle, config: RoomNoiseConfig) {
        let Ok(mut running) = self.running.lock() else {
            return;
        };
        if let Ok(mut c) = self.config.lock() {
            c.clone_from(&config);
        }
        if !config.enabled {
            if let Some(thread) = running.take() {
                thread.stop.store(true, Ordering::Release);
            }
            return;
        }
        if let Some(thread) = &*running {
            if let Ok(mut c) = thread.config.lock() {
                *c = config;
            }
            return;
        }
        let shared = Arc::new(Shared {
            config: Mutex::new(config),
            status: Mutex::new(RoomNoiseStatus {
                state: RoomNoiseState::Waiting,
                ..Default::default()
            }),
            stop: AtomicBool::new(false),
        });
        let thread = Listening {
            shared: shared.clone(),
            microphones: self.microphones.clone(),
            playing: audio.follow(),
            audio,
            calibration: state.calibration.clone(),
            placement: state.placement.clone(),
            open: None,
            follower: None,
            tried_at: None,
            last_played: None,
            sent: (Lift::Everything, 0.0),
        };
        let spawned = std::thread::Builder::new()
            .name("audio-ninja-room-noise".into())
            .spawn(move || thread.run());
        match spawned {
            Ok(_) => *running = Some(shared),
            Err(e) => warn!("cannot listen to the room: {e}"),
        }
    }
}

impl Drop for RoomNoiseService {
    fn drop(&mut self) {
        if let Ok(Some(thread)) = self.running.get_mut() {
            thread.stop.store(true, Ordering::Release);
        }
    }
}

/// How often the thread looks for new sound, and at everything else.
const TICK: Duration = Duration::from_millis(10);
const LOOK_AROUND: Duration = Duration::from_millis(100);
/// How long a microphone stays open after the music stopped: between two
/// titles it does.
const STAYS_OPEN: Duration = Duration::from_secs(5);
/// How long until a microphone that doesn't open is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(5);
/// Smaller changes aren't worth telling the engine about, dB.
const STEP_DB: f32 = 0.02;

struct Listening {
    shared: Arc<Shared>,
    microphones: MicrophoneFactory,
    audio: AudioEngineHandle,
    playing: Receiver<Arc<Playing>>,
    calibration: Arc<CalibrationService>,
    placement: Arc<PlacementService>,
    /// The open microphone, and which one was asked for.
    open: Option<(Box<dyn Microphone>, Option<String>)>,
    /// It outlives the microphone: it knows how quiet the room can be.
    follower: Option<(RoomFollower, Option<String>)>,
    tried_at: Option<Instant>,
    last_played: Option<Instant>,
    /// What the engine was told last.
    sent: (Lift, f32),
}

impl Listening {
    fn run(mut self) {
        info!("Listening to how noisy the room is");
        let clock = self.audio.clock();
        let mut looked_at = None;
        let mut config = RoomNoiseConfig::default();
        let mut untimed = None;
        while !self.shared.stop.load(Ordering::Acquire) {
            std::thread::sleep(TICK);
            for block in self.playing.try_iter().collect::<Vec<_>>() {
                untimed.clone_from(&block.untimed);
                if let Some((follower, _)) = &mut self.follower {
                    follower.played(&block.block);
                }
            }
            let heard = self.open.as_mut().map(|(mic, _)| mic.read());
            match heard {
                Some(Ok(samples)) => {
                    if let Some((follower, _)) = &mut self.follower {
                        follower.heard(samples, clock.now_ns());
                    }
                }
                Some(Err(e)) => {
                    self.open = None;
                    self.tried_at = Some(Instant::now());
                    self.unavailable(e);
                    continue;
                }
                None => {}
            }
            if looked_at.is_none_or(|at: Instant| at.elapsed() >= LOOK_AROUND) {
                looked_at = Some(Instant::now());
                config = self.shared.config();
                self.look_around(&config, untimed.as_deref());
            }
            if self.open.is_some() {
                let db = self.follower.as_ref().map_or(0.0, |(f, _)| f.boost_db());
                self.lift(config.lift, db);
            }
        }
        self.audio.set_lift(self.sent.0, 0.0);
    }

    fn lift(&mut self, lift: Lift, db: f32) {
        let (was, before) = self.sent;
        if was != lift || (db - before).abs() >= STEP_DB || (db == 0.0) != (before == 0.0) {
            self.audio.set_lift(lift, db);
            self.sent = (lift, db);
        }
    }

    fn unavailable(&mut self, problem: String) {
        self.lift(self.sent.0, 0.0);
        self.shared.set_status(RoomNoiseStatus {
            state: RoomNoiseState::Unavailable,
            problem: Some(problem),
            ..Default::default()
        });
    }

    /// Open or close the microphone as things are, and say how they are.
    fn look_around(&mut self, config: &RoomNoiseConfig, untimed: Option<&str>) {
        let snap = self.audio.snapshot();
        if self.calibration.status().running || self.placement.running() {
            self.open = None;
            return self.unavailable("a measurement needs the microphone".into());
        }
        if snap.processing.binaural {
            self.open = None;
            return self.unavailable("headphones play, and the room doesn't".into());
        }
        if snap.state != PlayState::Playing {
            if let Some((follower, _)) = &mut self.follower {
                follower.stopped();
            }
            if self.last_played.is_none_or(|t| t.elapsed() > STAYS_OPEN) {
                self.open = None;
                self.shared.set_status(RoomNoiseStatus {
                    state: RoomNoiseState::Waiting,
                    boost_db: self.sent.1,
                    ..Default::default()
                });
            }
            return;
        }
        self.last_played = Some(Instant::now());
        if let Some(output) = untimed {
            self.open = None;
            return self.unavailable(format!(
                "{output} plays seconds late, and nobody knows how many, so its sound can't be \
                 told from noise"
            ));
        }
        let wanted = &config.input_device;
        if self.open.as_ref().is_some_and(|(_, which)| which != wanted) {
            self.open = None;
            self.tried_at = None;
        }
        if self.open.is_none() {
            if self.tried_at.is_some_and(|at| at.elapsed() < TRY_AGAIN) {
                return;
            }
            self.tried_at = Some(Instant::now());
            match (self.microphones)(wanted.as_deref()) {
                Ok(mic) => self.opened(mic, wanted.clone()),
                Err(e) => return self.unavailable(e),
            }
        }
        let (Some((follower, _)), Some((mic, _))) = (&mut self.follower, &self.open) else {
            return;
        };
        let most = most_db(config, &snap.processing);
        follower.set(config.lift, most);
        let levels = follower.levels();
        let unheard = !follower.hears_music();
        let room = -snap.processing.volume_db;
        self.shared.set_status(RoomNoiseStatus {
            state: if levels.is_some() {
                RoomNoiseState::Listening
            } else {
                RoomNoiseState::Learning
            },
            problem: unheard.then(|| {
                "the microphone doesn't hear what plays; it may be in another room, or the wrong one"
                    .into()
            }),
            listening_to: Some(mic.name()),
            noise_risen_db: levels.map(|l| l.risen_db),
            music_above_noise_db: levels.and_then(|l| l.music_above_db),
            boost_db: self.sent.1,
            at_full_volume: room < most && follower.needed_db().unwrap_or(0.0) > room,
        });
    }

    fn opened(&mut self, mic: Box<dyn Microphone>, which: Option<String>) {
        let rate = mic.sample_rate();
        match &mut self.follower {
            Some((follower, same)) if *same == which => follower.microphone_opened(rate),
            // Another microphone, and what is quiet for it, isn't known.
            other => *other = Some((RoomFollower::new(rate), which.clone())),
        }
        self.open = Some((mic, which));
    }
}

/// By how much it may get louder with this processing.
fn most_db(config: &RoomNoiseConfig, processing: &ProcessingConfig) -> f32 {
    // The Night mode of the app; no other has this compression.
    if processing.drc == Some(DrcSetting::Music) {
        config.most_db.min(NIGHT_MOST_DB)
    } else {
        config.most_db
    }
}

#[derive(Serialize)]
pub struct RoomNoiseView {
    #[serde(flatten)]
    config: RoomNoiseConfig,
    status: RoomNoiseStatus,
}

/// GET /api/v1/room-noise
pub async fn get_room_noise(State(state): State<AppState>) -> Json<RoomNoiseView> {
    Json(RoomNoiseView {
        config: state.room_noise.config(),
        status: state.room_noise.status(),
    })
}

/// `POST /room-noise` body: what is left out stays.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomNoiseRequest {
    enabled: Option<bool>,
    /// An id or name from `GET /input/devices`; an empty one is the default.
    input_device: Option<String>,
    lift: Option<Lift>,
    most_db: Option<f32>,
}

/// POST /api/v1/room-noise
pub async fn set_room_noise(
    State(state): State<AppState>,
    Json(req): Json<RoomNoiseRequest>,
) -> Result<Json<RoomNoiseView>, ApiError> {
    let mut config = state.room_noise.config();
    config.enabled = req.enabled.unwrap_or(config.enabled);
    config.lift = req.lift.unwrap_or(config.lift);
    config.most_db = req.most_db.unwrap_or(config.most_db);
    config
        .validate()
        .map_err(|e| error_response(StatusCode::BAD_REQUEST, e))?;
    if let Some(device) = req.input_device {
        config.input_device = if device.is_empty() {
            None
        } else if config.input_device.as_ref() == Some(&device) {
            // One that is unplugged stays chosen.
            Some(device)
        } else {
            let known = state.engine.write().await.enumerate_input_devices();
            let known = known.unwrap_or_default();
            let found = known.iter().find(|d| d.id == device || d.name == device);
            let found = found.ok_or_else(|| {
                error_response(StatusCode::NOT_FOUND, format!("no input {device:?}"))
            })?;
            if !may_be_noisy(&found.device_type) {
                return Err(error_response(
                    StatusCode::BAD_REQUEST,
                    "what a computer plays says nothing about the room; choose a microphone",
                ));
            }
            Some(found.name.clone())
        };
    }
    let audio = state.engine.read().await.audio();
    state.room_noise.apply(&state, audio, config.clone());
    state.remember(move |cfg| cfg.room_noise = config).await;
    Ok(get_room_noise(State(state)).await)
}

/// Go on as saved.
pub fn restore(
    state: &AppState,
    audio: AudioEngineHandle,
    saved: &RoomNoiseConfig,
) -> Result<(), String> {
    saved.validate()?;
    state.room_noise.apply(state, audio, saved.clone());
    Ok(())
}
