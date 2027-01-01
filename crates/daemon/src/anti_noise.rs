// SPDX-License-Identifier: Apache-2.0

//! Less of a steady low hum at the seat (experimental, and only in a build
//! with the `anc` feature). How it works is in `audio_ninja::anti_noise`.
//!
//! - `GET /api/v1/anti-noise`: the settings, and how it goes.
//! - `POST /api/v1/anti-noise`: turn it on or off, or choose the microphone.
//!
//! It plays sound that nobody chose, so it is careful with that:
//!
//! - It is off whenever the daemon starts. Only the microphone is saved.
//! - It works only while nothing plays and nothing is measured. It can't tell
//!   a hum from the bass of the music, and the microphone is needed elsewhere.
//! - It uses wired outputs of this computer only.
//! - When it has failed [`FAILURES`] times, it stays silent until it is turned
//!   on again.

use std::sync::{Mutex, MutexGuard};

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::{error_response, ApiError};
use crate::inputs::may_be_noisy;
use crate::room_noise::MicrophoneFactory;
use crate::AppState;

/// Failures in a row after which it gives up.
pub const FAILURES: u32 = 3;

/// `[anti_noise]` in the setup file. That it is on isn't in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AntiNoiseConfig {
    /// The microphone at the seat, by its name; the system's default without
    /// one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_device: Option<String>,
}

impl AntiNoiseConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiNoiseState {
    #[default]
    Off,
    /// Silent, with the microphone closed, for the reason in `problem`.
    Paused,
    /// Looking for a steady hum, without playing anything.
    Listening,
    /// Playing the hum softly on each speaker in turn.
    Measuring,
    Cancelling,
    /// Silent for some seconds after it stopped itself.
    Resting,
    /// Silent until it is turned on again: it has failed too often.
    GaveUp,
    /// It can't work now; `problem` says why.
    Unavailable,
}

/// A hum that it works on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CancelledTone {
    pub hz: f64,
    /// How much quieter the microphone hears it than before, dB.
    pub quieter_db: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AntiNoiseStatus {
    pub state: AntiNoiseState,
    pub problem: Option<String>,
    /// Why it stopped itself last, since it was turned on.
    pub stopped: Option<String>,
    /// The microphone that is open.
    pub listening_to: Option<String>,
    pub tones: Vec<CancelledTone>,
    /// The names of the speakers that play anti-noise.
    pub speakers: Vec<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Why this build can't do it.
fn unavailable() -> Option<&'static str> {
    (!cfg!(feature = "anc")).then_some("this build of Audio Ninja has no anti-noise (feature anc)")
}

pub struct AntiNoiseService {
    #[cfg_attr(not(feature = "anc"), allow(dead_code))]
    microphones: MicrophoneFactory,
    config: Mutex<AntiNoiseConfig>,
    #[cfg(feature = "anc")]
    running: Mutex<Option<work::Running>>,
}

impl AntiNoiseService {
    pub fn new(microphones: MicrophoneFactory) -> Self {
        Self {
            microphones,
            config: Mutex::default(),
            #[cfg(feature = "anc")]
            running: Mutex::default(),
        }
    }

    /// Take over what was saved. It stays off.
    pub fn restore(&self, saved: &AntiNoiseConfig) {
        *lock(&self.config) = saved.clone();
    }

    /// How it goes, while it is on.
    fn status(&self) -> Option<AntiNoiseStatus> {
        #[cfg(feature = "anc")]
        return lock(&self.running).as_ref().map(work::Running::status);
        #[cfg(not(feature = "anc"))]
        None
    }

    fn view(&self) -> AntiNoiseView {
        let status = self.status();
        AntiNoiseView {
            available: unavailable().is_none(),
            unavailable: unavailable(),
            enabled: status.is_some(),
            config: lock(&self.config).clone(),
            status: status.unwrap_or_default(),
        }
    }
}

#[derive(Serialize)]
pub struct AntiNoiseView {
    /// This build has it.
    available: bool,
    /// Why not.
    unavailable: Option<&'static str>,
    enabled: bool,
    #[serde(flatten)]
    config: AntiNoiseConfig,
    status: AntiNoiseStatus,
}

/// GET /api/v1/anti-noise
pub async fn get_anti_noise(State(state): State<AppState>) -> Json<AntiNoiseView> {
    Json(state.anti_noise.view())
}

/// `POST /anti-noise` body: what is left out stays.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntiNoiseRequest {
    /// Turning it on again starts it afresh.
    enabled: Option<bool>,
    /// An id or name from `GET /input/devices`; an empty one is the default.
    input_device: Option<String>,
}

/// POST /api/v1/anti-noise
pub async fn set_anti_noise(
    State(state): State<AppState>,
    Json(req): Json<AntiNoiseRequest>,
) -> Result<Json<AntiNoiseView>, ApiError> {
    if let Some(why) = unavailable().filter(|_| req.enabled == Some(true)) {
        return Err(error_response(StatusCode::CONFLICT, why));
    }
    let service = state.anti_noise.clone();
    let old = lock(&service.config).clone();
    let mut config = old.clone();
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
    let changed = config != old;
    *lock(&service.config) = config.clone();
    #[cfg(feature = "anc")]
    {
        let on = req.enabled.unwrap_or(lock(&service.running).is_some());
        if !on {
            service.stop();
        } else if req.enabled == Some(true) || changed {
            let audio = state.engine.read().await.audio();
            service.start(&state, audio);
        }
    }
    if changed {
        state.remember(move |cfg| cfg.anti_noise = config).await;
    }
    Ok(Json(service.view()))
}

#[cfg(feature = "anc")]
pub use work::choose;

#[cfg(feature = "anc")]
mod work {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use audio_ninja::anti_noise::{Session, Speaker, Stage, Stop};
    use audio_ninja::sink::time_origin;
    use audio_ninja::SpeakerKind;
    use tracing::{info, warn};

    use super::{lock, AntiNoiseService, AntiNoiseState, AntiNoiseStatus, CancelledTone, FAILURES};
    use crate::audio_engine::{AudioEngineHandle, EngineSnapshot, PlayState, WiredSpeaker};
    use crate::calibrate::CalibrationService;
    use crate::placement::PlacementService;
    use crate::room_noise::{Microphone, MicrophoneFactory, RoomNoiseService};
    use crate::AppState;

    /// How often it looks for new sound, and at everything else.
    const TICK: Duration = Duration::from_millis(5);
    const LOOK_AROUND: Duration = Duration::from_millis(50);
    /// How long nothing must have played: between two titles nothing does.
    const AFTER_MUSIC: Duration = Duration::from_secs(3);
    /// How long until something that couldn't be opened is tried again.
    const TRY_AGAIN: Duration = Duration::from_secs(5);
    const REST: Duration = Duration::from_secs(10);
    /// Working for so long, it hasn't failed.
    const WORKED: Duration = Duration::from_secs(20);
    /// Speakers that are used at most, and how many are wanted.
    const MOST_SPEAKERS: usize = 4;
    const WANTED_SPEAKERS: usize = 2;

    /// What the thread and everyone else share.
    struct Shared {
        status: Mutex<AntiNoiseStatus>,
        stop: AtomicBool,
    }

    pub(super) struct Running {
        shared: Arc<Shared>,
        thread: Option<JoinHandle<()>>,
    }

    impl Running {
        pub fn status(&self) -> AntiNoiseStatus {
            lock(&self.shared.status).clone()
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.shared.stop.store(true, Ordering::Release);
        }
    }

    impl AntiNoiseService {
        pub(super) fn stop(&self) {
            *lock(&self.running) = None;
        }

        pub(super) fn start(&self, state: &AppState, audio: AudioEngineHandle) {
            let mut running = lock(&self.running);
            let before = running.take().and_then(|mut r| r.thread.take());
            let shared = Arc::new(Shared {
                status: Mutex::new(AntiNoiseStatus {
                    state: AntiNoiseState::Listening,
                    ..Default::default()
                }),
                stop: AtomicBool::new(false),
            });
            let worker = Worker {
                shared: shared.clone(),
                audio,
                microphones: self.microphones.clone(),
                device: lock(&self.config).input_device.clone(),
                calibration: state.calibration.clone(),
                placement: state.placement.clone(),
                room_noise: state.room_noise.clone(),
                open: None,
                quiet_since: None,
                wait: None,
                failures: 0,
                stopped: None,
            };
            let spawned = std::thread::Builder::new()
                .name("audio-ninja-anti-noise".into())
                .spawn(move || {
                    // The one before has the microphone until it ends.
                    if let Some(before) = before {
                        let _ = before.join();
                    }
                    worker.run();
                });
            match spawned {
                Ok(thread) => {
                    *running = Some(Running {
                        shared,
                        thread: Some(thread),
                    })
                }
                Err(e) => warn!("no anti-noise: {e}"),
            }
        }
    }

    /// The speakers to try: the subwoofers, and the nearest others while those
    /// are fewer than two.
    pub fn choose(mut speakers: Vec<WiredSpeaker>) -> Vec<WiredSpeaker> {
        speakers.sort_by(|a, b| {
            let rank = |s: &WiredSpeaker| s.speaker.kind != SpeakerKind::Subwoofer;
            let near = a.speaker.distance.total_cmp(&b.speaker.distance);
            rank(a).cmp(&rank(b)).then(near)
        });
        let subwoofer = |s: &&WiredSpeaker| s.speaker.kind == SpeakerKind::Subwoofer;
        let subwoofers = speakers.iter().filter(subwoofer).count();
        speakers.truncate(subwoofers.clamp(WANTED_SPEAKERS, MOST_SPEAKERS));
        speakers
    }

    /// What its sound goes through. Another one has to be measured again.
    #[derive(Clone, PartialEq)]
    struct Path {
        default_sink: Option<String>,
        routes: Vec<(String, String, usize)>,
        layout: Vec<String>,
    }

    impl Path {
        fn of(snap: &EngineSnapshot) -> Self {
            let route = |r: &audio_ninja::router::Route| {
                (r.speaker_id.clone(), r.sink_id.clone(), r.channel)
            };
            Self {
                default_sink: snap.default_sink.clone(),
                routes: snap.routes.iter().map(route).collect(),
                layout: snap.layout_speakers.clone(),
            }
        }
    }

    struct Open {
        session: Session,
        mic: Box<dyn Microphone>,
        /// The names of the session's speakers.
        speakers: Vec<String>,
        path: Path,
        cancelling_since: Option<Instant>,
    }

    struct Worker {
        shared: Arc<Shared>,
        audio: AudioEngineHandle,
        microphones: MicrophoneFactory,
        device: Option<String>,
        calibration: Arc<CalibrationService>,
        placement: Arc<PlacementService>,
        room_noise: Arc<RoomNoiseService>,
        open: Option<Open>,
        quiet_since: Option<Instant>,
        /// Nothing is tried before then.
        wait: Option<Instant>,
        failures: u32,
        stopped: Option<String>,
    }

    fn now_ns() -> i64 {
        time_origin().elapsed().as_nanos() as i64
    }

    impl Worker {
        fn run(mut self) {
            info!("Looking for a hum at the seat (experimental)");
            let mut looked_at: Option<Instant> = None;
            while !self.shared.stop.load(Ordering::Acquire) {
                std::thread::sleep(TICK);
                if looked_at.is_none_or(|at| at.elapsed() >= LOOK_AROUND) {
                    looked_at = Some(Instant::now());
                    self.look_around();
                }
                self.step();
            }
        }

        fn say(&self, state: AntiNoiseState, problem: Option<String>) {
            *lock(&self.shared.status) = AntiNoiseStatus {
                state,
                problem,
                stopped: self.stopped.clone(),
                ..Default::default()
            };
        }

        /// Begin, go on or end as things are, and say how they are.
        fn look_around(&mut self) {
            if self.failures >= FAILURES {
                return self.say(AntiNoiseState::GaveUp, None);
            }
            let snap = self.audio.snapshot();
            if let Some(why) = self.in_the_way(&snap) {
                self.open = None;
                return self.say(AntiNoiseState::Paused, Some(why.into()));
            }
            let path = Path::of(&snap);
            if self.open.as_ref().is_some_and(|o| o.path != path) {
                self.ended(Stop::PathChanged);
            }
            match &self.open {
                Some(open) => self.describe(open),
                None if self.wait.is_some_and(|until| Instant::now() < until) => {}
                None => {
                    if let Err(problem) = self.begin(path) {
                        self.wait = Some(Instant::now() + TRY_AGAIN);
                        self.say(AntiNoiseState::Unavailable, Some(problem));
                    }
                }
            }
        }

        fn in_the_way(&mut self, snap: &EngineSnapshot) -> Option<&'static str> {
            if self.calibration.status().running || self.placement.running() {
                return Some("a measurement needs the microphone");
            }
            if snap.state == PlayState::Playing || snap.test_tone.is_some() {
                self.quiet_since = None;
                return Some("something plays");
            }
            let quiet_since = *self.quiet_since.get_or_insert_with(Instant::now);
            if quiet_since.elapsed() < AFTER_MUSIC {
                return Some("something has just played");
            }
            if snap.processing.binaural {
                return Some("headphones play, and the room doesn't");
            }
            // It closes the microphone some seconds after the music.
            if self.room_noise.status().listening_to.is_some() {
                return Some("Room noise still uses the microphone");
            }
            None
        }

        fn begin(&mut self, path: Path) -> Result<(), String> {
            let wired = self.audio.wired_speakers().map_err(|e| e.to_string())?;
            let chosen = choose(wired);
            if chosen.is_empty() {
                return Err(
                    "no speaker is wired to this computer; network and Bluetooth speakers play \
                     too late for this"
                        .into(),
                );
            }
            let mic = (self.microphones)(self.device.as_deref())?;
            let speaker = |s: &WiredSpeaker| Speaker {
                output: s.overlay.clone(),
                channel: s.channel,
            };
            let speakers: Vec<Speaker> = chosen.iter().map(speaker).collect();
            let open = Open {
                session: Session::new(&speakers, mic.sample_rate(), now_ns()),
                mic,
                speakers: chosen.into_iter().map(|s| s.speaker.name).collect(),
                path,
                cancelling_since: None,
            };
            self.describe(&open);
            self.open = Some(open);
            Ok(())
        }

        fn step(&mut self) {
            let Some(open) = &mut self.open else {
                return;
            };
            let heard = match open.mic.read() {
                Ok(heard) => heard,
                Err(e) => {
                    self.open = None;
                    self.wait = Some(Instant::now() + TRY_AGAIN);
                    return self.say(AntiNoiseState::Unavailable, Some(e));
                }
            };
            let stop = open.session.step(&heard, now_ns());
            if open.session.stage() == Stage::Cancelling {
                let since = *open.cancelling_since.get_or_insert_with(Instant::now);
                if since.elapsed() > WORKED {
                    self.failures = 0;
                }
            }
            if let Some(stop) = stop {
                self.ended(stop);
            }
        }

        /// The session is over.
        fn ended(&mut self, stop: Stop) {
            let Some(open) = self.open.take() else {
                return;
            };
            let soon = open.cancelling_since.is_some_and(|s| s.elapsed() < WORKED);
            let failed = stop.is_failure() || (stop == Stop::Louder && soon);
            info!("Anti-noise has stopped: {}", why(stop));
            self.stopped = Some(why(stop).into());
            let rest = match stop {
                Stop::Gone | Stop::PathChanged => Duration::from_secs(1),
                Stop::NoMicrophone => TRY_AGAIN,
                _ => REST,
            };
            self.failures += u32::from(failed);
            self.wait = Some(Instant::now() + rest);
            self.say(AntiNoiseState::Resting, None);
        }

        fn describe(&self, open: &Open) {
            let stage = open.session.stage();
            let tones = open.session.tones();
            let cancelling = stage == Stage::Cancelling;
            let tone = |t: &audio_ninja::anti_noise::ToneStatus| CancelledTone {
                hz: t.hz,
                quieter_db: if cancelling {
                    20.0 * (t.before / t.now.max(1e-9)).log10()
                } else {
                    0.0
                },
            };
            let used = open.session.used().into_iter();
            *lock(&self.shared.status) = AntiNoiseStatus {
                state: match stage {
                    Stage::Listening => AntiNoiseState::Listening,
                    Stage::Measuring => AntiNoiseState::Measuring,
                    Stage::Cancelling => AntiNoiseState::Cancelling,
                },
                problem: None,
                stopped: self.stopped.clone(),
                listening_to: Some(open.mic.name()),
                tones: tones.iter().map(tone).collect(),
                speakers: if cancelling {
                    used.map(|i| open.speakers[i].clone()).collect()
                } else {
                    Vec::new()
                },
            };
        }
    }

    fn why(stop: Stop) -> &'static str {
        match stop {
            Stop::Diverged => "the hum got louder while it played",
            Stop::NoUse => "the hum didn't get quieter",
            Stop::TooWeak => {
                "the microphone hardly hears the speakers, or they are too weak for this hum"
            }
            Stop::Restless => "the room was too noisy to measure the speakers",
            Stop::Louder => "the room got louder",
            Stop::Gone => "the hum was over",
            Stop::NoMicrophone => "no more sound came from the microphone",
            Stop::PathChanged => "an output was changed, or its sound had a gap",
        }
    }

    #[cfg(test)]
    mod tests {
        use audio_ninja::sink::overlay::overlay;
        use audio_ninja::SpeakerDescriptor;

        use super::*;
        use crate::OutputKind;

        fn wired(name: &str, distance: f32, kind: SpeakerKind) -> WiredSpeaker {
            let mut speaker = SpeakerDescriptor::new(name, 0.0, 0.0, distance);
            speaker.kind = kind;
            WiredSpeaker {
                speaker,
                overlay: Arc::new(overlay(48_000, 1).0),
                channel: 0,
            }
        }

        #[test]
        fn test_subwoofers_come_first_then_the_nearest() {
            use SpeakerKind::{FullRange, Subwoofer};
            let names = |speakers: Vec<WiredSpeaker>| {
                let chosen = choose(speakers).into_iter();
                chosen.map(|s| s.speaker.name).collect::<Vec<_>>()
            };
            let far = wired("far", 3.0, FullRange);
            let near = wired("near", 1.0, FullRange);
            let sub = |i: u8| wired(&format!("sub{i}"), 2.0, Subwoofer);
            assert_eq!(names(vec![far.clone(), near.clone()]), ["near", "far"]);
            let one = vec![far.clone(), near.clone(), sub(1)];
            assert_eq!(names(one), ["sub1", "near"]);
            let many = [vec![near, far], (1..=5).map(sub).collect()].concat();
            assert_eq!(names(many), ["sub1", "sub2", "sub3", "sub4"]);
        }

        /// A worker on a daemon without sound, whose microphone hears nothing.
        fn worker(state: &AppState, audio: AudioEngineHandle) -> Worker {
            Worker {
                shared: Arc::new(Shared {
                    status: Mutex::default(),
                    stop: AtomicBool::new(false),
                }),
                audio,
                microphones: Arc::new(|_| Ok(Box::new(Deaf) as Box<dyn Microphone>)),
                device: None,
                calibration: state.calibration.clone(),
                placement: state.placement.clone(),
                room_noise: state.room_noise.clone(),
                open: None,
                quiet_since: Instant::now().checked_sub(AFTER_MUSIC),
                wait: None,
                failures: 0,
                stopped: None,
            }
        }

        struct Deaf;

        impl Microphone for Deaf {
            fn name(&self) -> String {
                "Deaf".into()
            }
            fn sample_rate(&self) -> u32 {
                16_000
            }
            fn read(&mut self) -> Result<Vec<f32>, String> {
                Ok(vec![0.0; 80])
            }
        }

        #[tokio::test]
        async fn test_it_gives_up_after_failing_again_and_again() {
            let state = AppState::new(OutputKind::Null);
            let audio = state.engine.read().await.audio();
            let mut worker = worker(&state, audio);
            let states = tokio::task::spawn_blocking(move || {
                let mut states = Vec::new();
                for stop in [
                    Stop::Diverged,
                    Stop::Gone,
                    Stop::NoUse,
                    Stop::Louder,
                    Stop::TooWeak,
                ] {
                    worker.wait = None;
                    worker.look_around();
                    assert!(worker.open.is_some(), "{stop:?}");
                    worker.ended(stop);
                    worker.look_around();
                    states.push((worker.failures, lock(&worker.shared.status).state));
                }
                worker.wait = None;
                worker.look_around();
                assert!(worker.open.is_none(), "it stays silent");
                states
            });
            use AntiNoiseState::{GaveUp, Resting};
            assert_eq!(
                states.await.unwrap(),
                // What isn't its fault doesn't count.
                [
                    (1, Resting),
                    (1, Resting),
                    (2, Resting),
                    (2, Resting),
                    (3, GaveUp)
                ]
            );
        }
    }
}
