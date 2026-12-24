// SPDX-License-Identifier: Apache-2.0

//! Room calibration: measure every speaker with a microphone at the
//! listening position, then write delay, trim and EQ into the routes.
//!
//! A run plays one [`SweepSequence`] through the engine (every speaker in
//! turn, then the first again) while one recording runs, and analyses it
//! with [`analyze_sequence`] and [`solve_room`]. It runs on its own thread;
//! the API polls [`CalibrationService::status`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use audio_ninja::calibration::{
    analyze_sequence, solve_room, Response, SpeakerCorrection, SweepSequence,
};
use audio_ninja::input::{open_recorder, Recorder};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::audio_engine::{AudioEngineHandle, SignalPlan};

/// Opens a recorder on an input device (`None` = default) at a sample rate.
pub type RecorderFactory =
    Arc<dyn Fn(Option<&str>, u32) -> Result<Box<dyn Recorder>, String> + Send + Sync>;

/// Records from the system's input devices.
pub fn system_recorder() -> RecorderFactory {
    Arc::new(|device, rate| open_recorder(device, rate).map_err(|e| e.to_string()))
}

pub const SWEEP_SECONDS: (f64, f64) = (1.0, 10.0);
pub const LEVEL_DB: (f64, f64) = (-40.0, -3.0);
const DEFAULT_SWEEP_SECONDS: f64 = 3.0;
const DEFAULT_LEVEL_DB: f64 = -12.0;
/// Silence after each sweep, for the room to decay.
const TAIL_SECONDS: f64 = 1.0;
/// Recording runs this long before the first sweep and after the last.
const PRE_ROLL: Duration = Duration::from_millis(200);
const POST_ROLL: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(50);
/// Share of the progress bar spent playing; the rest is analysis.
const PLAY_SHARE: f32 = 0.9;

/// `POST /calibration/start` body; every field is optional.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CalibrationRequest {
    /// Speakers to measure, in order; all layout speakers by default.
    pub speakers: Option<Vec<String>>,
    /// Input device id or name; the system default if absent.
    pub input_device: Option<String>,
    pub sweep_seconds: Option<f64>,
    /// Sweep level in dBFS.
    pub level_db: Option<f64>,
}

impl CalibrationRequest {
    pub fn sweep_seconds(&self) -> f64 {
        self.sweep_seconds.unwrap_or(DEFAULT_SWEEP_SECONDS)
    }

    pub fn level_db(&self) -> f64 {
        self.level_db.unwrap_or(DEFAULT_LEVEL_DB)
    }

    pub fn validate(&self) -> Result<(), String> {
        let in_range = |v: f64, (lo, hi): (f64, f64)| v.is_finite() && (lo..=hi).contains(&v);
        if !in_range(self.sweep_seconds(), SWEEP_SECONDS) {
            return Err(format!(
                "sweep_seconds must be {} to {}",
                SWEEP_SECONDS.0, SWEEP_SECONDS.1
            ));
        }
        if !in_range(self.level_db(), LEVEL_DB) {
            return Err(format!("level_db must be {} to {}", LEVEL_DB.0, LEVEL_DB.1));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationPhase {
    #[default]
    Idle,
    Measuring,
    Analyzing,
    Done,
    Failed,
    Cancelled,
}

/// One speaker's measurement and correction.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeakerResult {
    #[serde(flatten)]
    pub correction: SpeakerCorrection,
    /// Impulse peak over the noise before it, when it could be measured.
    pub snr_db: Option<f64>,
    /// 1/6-octave smoothed response before correction.
    pub response: Response,
}

/// What `GET /calibration/status` returns.
#[derive(Clone, Debug, Default, Serialize)]
pub struct CalibrationStatus {
    pub state: CalibrationPhase,
    /// Measuring or analysing.
    pub running: bool,
    /// 0 to 1.
    pub progress: f32,
    /// Speaker whose sweep is playing.
    pub current_speaker: Option<String>,
    pub speakers: Vec<String>,
    pub sample_rate: Option<u32>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    /// How much faster the microphone's clock ran than the output's.
    pub drift_ppm: Option<f64>,
    pub results: Vec<SpeakerResult>,
    /// Number of speakers measured.
    pub measurements: usize,
    /// The results have been written to the routes.
    pub applied: bool,
}

/// Why a run could not start.
#[derive(Debug)]
pub enum StartError {
    Busy,
    Invalid(String),
}

enum RunError {
    Cancelled,
    Failed(String),
}

impl<E: ToString> From<E> for RunError {
    fn from(e: E) -> Self {
        Self::Failed(e.to_string())
    }
}

/// The calibration run and its last result.
pub struct CalibrationService {
    status: Mutex<CalibrationStatus>,
    cancel: AtomicBool,
    recorder: RecorderFactory,
}

impl CalibrationService {
    pub fn new(recorder: RecorderFactory) -> Self {
        Self {
            status: Mutex::new(CalibrationStatus::default()),
            cancel: AtomicBool::new(false),
            recorder,
        }
    }

    pub fn status(&self) -> CalibrationStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn update(&self, f: impl FnOnce(&mut CalibrationStatus)) {
        if let Ok(mut s) = self.status.lock() {
            f(&mut s);
        }
    }

    /// Start measuring `speakers` (id, is LFE) on a background thread.
    pub fn start(
        self: &Arc<Self>,
        audio: AudioEngineHandle,
        speakers: Vec<(String, bool)>,
        req: CalibrationRequest,
    ) -> Result<(), StartError> {
        req.validate().map_err(StartError::Invalid)?;
        if speakers.is_empty() {
            return Err(StartError::Invalid("no speakers to measure".into()));
        }
        {
            let mut s = self.status.lock().map_err(|_| StartError::Busy)?;
            if s.running {
                return Err(StartError::Busy);
            }
            *s = CalibrationStatus {
                state: CalibrationPhase::Measuring,
                running: true,
                speakers: speakers.iter().map(|(id, _)| id.clone()).collect(),
                ..Default::default()
            };
        }
        self.cancel.store(false, Ordering::SeqCst);
        let me = self.clone();
        std::thread::Builder::new()
            .name("audio-ninja-calibration".into())
            .spawn(move || me.run(audio, speakers, req))
            .map_err(|e| StartError::Invalid(e.to_string()))?;
        Ok(())
    }

    /// Ask a running measurement to stop. Returns false if none is running.
    pub fn cancel(&self) -> bool {
        let running = self.status().running;
        if running {
            self.cancel.store(true, Ordering::SeqCst);
        }
        running
    }

    /// Corrections of the last finished run.
    pub fn results(&self) -> Option<Vec<SpeakerCorrection>> {
        let s = self.status();
        (s.state == CalibrationPhase::Done)
            .then(|| s.results.into_iter().map(|r| r.correction).collect())
    }

    pub fn mark_applied(&self) {
        self.update(|s| s.applied = true);
    }

    fn run(
        &self,
        audio: AudioEngineHandle,
        speakers: Vec<(String, bool)>,
        req: CalibrationRequest,
    ) {
        let outcome = self.measure(&audio, speakers, &req);
        // Whatever happened, leave the speakers silent.
        let _ = audio.test_tone(None);
        self.update(|s| {
            s.running = false;
            s.current_speaker = None;
            match outcome {
                Ok(()) => {
                    s.state = CalibrationPhase::Done;
                    s.progress = 1.0;
                }
                Err(RunError::Cancelled) => s.state = CalibrationPhase::Cancelled,
                Err(RunError::Failed(e)) => {
                    warn!("calibration failed: {e}");
                    s.state = CalibrationPhase::Failed;
                    s.error = Some(e);
                }
            }
        });
    }

    fn measure(
        &self,
        audio: &AudioEngineHandle,
        speakers: Vec<(String, bool)>,
        req: &CalibrationRequest,
    ) -> Result<(), RunError> {
        let rate = audio.output_rate()?;
        let seq = SweepSequence::new(speakers, req.sweep_seconds(), TAIL_SECONDS, rate);
        let plan = SignalPlan {
            signal: Arc::new(seq.signal(req.level_db())),
            steps: seq
                .starts
                .iter()
                .enumerate()
                .map(|(i, &start)| (seq.speakers[seq.step_speaker(i)].0.clone(), start))
                .collect(),
            total_frames: seq.total_frames,
        };
        self.update(|s| s.sample_rate = Some(rate));

        let recorder = (self.recorder)(req.input_device.as_deref(), rate)?;
        if recorder.sample_rate() != rate {
            return Err(RunError::Failed(format!(
                "the input records at {} Hz, the outputs play at {rate} Hz",
                recorder.sample_rate()
            )));
        }
        info!(
            "calibrating {} speakers at {rate} Hz ({:.1} s)",
            seq.speakers.len(),
            seq.total_frames as f64 / rate as f64
        );
        std::thread::sleep(PRE_ROLL);
        audio.play_signal(plan)?;

        let budget = Duration::from_secs_f64(seq.total_frames as f64 / rate as f64)
            + Duration::from_secs(10);
        let deadline = Instant::now() + budget;
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                return Err(RunError::Cancelled);
            }
            let Some(m) = audio.snapshot().measurement else {
                return Err(RunError::Failed(
                    "the measurement was interrupted (playback or the test tone took over)".into(),
                ));
            };
            let step = seq.step_at(m.played_frames);
            self.update(|s| {
                s.progress = PLAY_SHARE * m.played_frames as f32 / m.total_frames.max(1) as f32;
                s.current_speaker = step.map(|i| seq.speakers[seq.step_speaker(i)].0.clone());
            });
            if m.played_frames >= m.total_frames {
                break;
            }
            if Instant::now() > deadline {
                return Err(RunError::Failed(
                    "playback stalled during the measurement".into(),
                ));
            }
            std::thread::sleep(POLL);
        }
        std::thread::sleep(POST_ROLL);
        let _ = audio.test_tone(None);
        let recording = recorder.finish()?;

        self.update(|s| {
            s.state = CalibrationPhase::Analyzing;
            s.current_speaker = None;
        });
        let analysis = analyze_sequence(&recording, &seq)?;
        let corrections = solve_room(&analysis.measurements, rate);
        let results: Vec<SpeakerResult> = corrections
            .into_iter()
            .zip(&analysis.measurements)
            .zip(&analysis.snr_db)
            .map(|((correction, m), snr)| SpeakerResult {
                correction,
                snr_db: *snr,
                response: m.analysis.response.clone(),
            })
            .collect();
        self.update(|s| {
            s.measurements = results.len();
            s.results = results;
            s.drift_ppm = Some(analysis.drift_ppm);
            s.warnings = analysis.warnings;
        });
        Ok(())
    }
}
