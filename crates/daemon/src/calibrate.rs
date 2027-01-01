// SPDX-License-Identifier: Apache-2.0

//! Room calibration: measure every speaker with a microphone at the
//! listening position, then write delay, trim and EQ into the routes.
//!
//! A run plays one [`SweepSequence`] through the engine (a moment of quiet
//! and a few sweeps for every speaker in turn, then the first again) while
//! one recording runs. [`SequenceAnalyzer`] follows it speaker by speaker and
//! ends it early when the room is too noisy; [`solve_room`] makes the
//! corrections. It runs on its own thread; the API polls
//! [`CalibrationService::status`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use audio_ninja::calibration::{
    compute_rms, rms_to_db, solve_room, BandSnr, MeasureError, Response, SequenceAnalyzer,
    SpeakerCorrection, Stage, SweepSequence,
};
use audio_ninja::input::{open_recorder, Recorder, MAX_RECORDING_SECONDS};
use audio_ninja::microphone::Hearing;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::audio_engine::{AudioEngineHandle, SignalPlan};

/// Opens a recorder on an input device (`None` = default) at a sample rate.
/// It is also told where the microphone should be, in metres to the right of
/// the seat and in front of it: a simulated one goes there by itself.
pub type RecorderFactory =
    Arc<dyn Fn(Option<&str>, u32, (f64, f64)) -> Result<Box<dyn Recorder>, String> + Send + Sync>;

/// Records from the system's input devices.
pub fn system_recorder() -> RecorderFactory {
    Arc::new(|device, rate, _at| open_recorder(device, rate).map_err(|e| e.to_string()))
}

pub const SWEEP_SECONDS: (f64, f64) = (1.0, 10.0);
pub const LEVEL_DB: (f64, f64) = (-40.0, -3.0);
pub const REPEATS: (usize, usize) = (1, 5);
const DEFAULT_SWEEP_SECONDS: f64 = 3.0;
const DEFAULT_LEVEL_DB: f64 = -12.0;
const DEFAULT_REPEATS: usize = 3;
/// Quiet before each speaker, to hear the room's own noise.
const NOISE_SECONDS: f64 = 2.0;
/// How much louder a noisy room's next try is, at most.
const LOUDER_DB: f64 = 6.0;
/// The most a louder try may bring the microphone to, in dBFS.
const MIC_PEAK_DB: f64 = -1.0;
/// What the microphone's level is measured over.
const METER_SECONDS: f64 = 0.4;
/// What a silent microphone reads.
const SILENCE_DB: f32 = -120.0;
/// Silence after each sweep, for the room to decay.
const TAIL_SECONDS: f64 = 1.0;
/// Recording runs this long before the first sweep and after the last.
const PRE_ROLL: Duration = Duration::from_millis(200);
const POST_ROLL: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(50);
/// Share of the progress bar spent playing; the rest is analysis.
const PLAY_SHARE: f32 = 0.9;

/// `POST /calibration/start` body; every field is optional.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CalibrationRequest {
    /// Speakers to measure, in order; all layout speakers by default.
    pub speakers: Option<Vec<String>>,
    /// Input device id or name; the system default if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_device: Option<String>,
    pub sweep_seconds: Option<f64>,
    /// Sweep level in dBFS.
    pub level_db: Option<f64>,
    /// Sweeps of each speaker, to average.
    pub repeats: Option<usize>,
}

impl CalibrationRequest {
    pub fn sweep_seconds(&self) -> f64 {
        self.sweep_seconds.unwrap_or(DEFAULT_SWEEP_SECONDS)
    }

    pub fn level_db(&self) -> f64 {
        self.level_db.unwrap_or(DEFAULT_LEVEL_DB)
    }

    pub fn repeats(&self) -> usize {
        self.repeats.unwrap_or(DEFAULT_REPEATS)
    }

    /// How long measuring `speakers` speakers takes.
    fn seconds(&self, speakers: usize) -> f64 {
        let sweep = self.sweep_seconds() + TAIL_SECONDS;
        speakers as f64 * (NOISE_SECONDS + self.repeats() as f64 * sweep) + sweep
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
        if !(REPEATS.0..=REPEATS.1).contains(&self.repeats()) {
            return Err(format!("repeats must be {} to {}", REPEATS.0, REPEATS.1));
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

/// What a measuring run is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationStep {
    /// Listening to the room before a speaker plays.
    Noise,
    Sweep,
    /// The first speaker once more, to see that nothing has changed.
    Check,
}

/// What the microphone hears, in dBFS (RMS).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MicLevel {
    pub level_db: f32,
    /// The room alone, before the speaker that plays.
    pub noise_db: Option<f32>,
}

/// One speaker's measurement and correction.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeakerResult {
    #[serde(flatten)]
    pub correction: SpeakerCorrection,
    /// Impulse peak over the noise before it, when it could be measured.
    pub snr_db: Option<f64>,
    /// The speaker's level over what noise adds to its response, by band.
    pub bands: Vec<BandSnr>,
    /// Sweeps that were averaged; a sudden noise spoiled the others.
    pub sweeps_used: usize,
    /// 1/6-octave smoothed response before correction.
    pub response: Response,
}

/// When the sound of each speaker arrived, for finding out where it stands
/// ([`crate::placement`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Timing {
    /// All speakers play on one output, which kept its timing: their arrivals
    /// can be compared exactly.
    pub one_output: bool,
    pub speakers: Vec<TimedSpeaker>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimedSpeaker {
    pub id: String,
    pub is_lfe: bool,
    /// The output and the channel it played on, if it is known.
    pub wire: Option<(String, usize)>,
    /// The first sound straight from the speaker, from an unknown start.
    pub arrival_s: f64,
}

/// What `GET /calibration/status` returns.
#[derive(Clone, Debug, Default, Serialize)]
pub struct CalibrationStatus {
    pub state: CalibrationPhase,
    /// Measuring or analysing.
    pub running: bool,
    /// 0 to 1.
    pub progress: f32,
    /// Speaker being measured.
    pub current_speaker: Option<String>,
    pub step: Option<CalibrationStep>,
    /// Which of the speaker's sweeps plays, from 1.
    pub sweep: Option<usize>,
    /// While measuring.
    pub mic: Option<MicLevel>,
    /// What the run was started with, defaults filled in.
    pub request: Option<CalibrationRequest>,
    pub speakers: Vec<String>,
    pub sample_rate: Option<u32>,
    pub error: Option<String>,
    /// The room was too noisy: a level worth trying instead.
    pub louder_db: Option<f64>,
    pub warnings: Vec<String>,
    /// How much faster the microphone's clock ran than the output's.
    pub drift_ppm: Option<f64>,
    pub results: Vec<SpeakerResult>,
    /// Number of speakers measured.
    pub measurements: usize,
    /// The results have been written to the routes.
    pub applied: bool,
    /// Counts the runs.
    #[serde(skip)]
    pub run: u64,
    /// Once done.
    #[serde(skip)]
    pub timing: Option<Timing>,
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
    /// Too noisy at this level; the loudest sample recorded.
    Noisy(String, f32),
}

impl RunError {
    fn measuring(e: MeasureError, recording: &[f32]) -> Self {
        if e.louder_helps() {
            let peak = recording.iter().fold(0.0f32, |p, x| p.max(x.abs()));
            Self::Noisy(e.to_string(), peak)
        } else {
            Self::Failed(e.to_string())
        }
    }
}

/// The level to try after `level_db` was lost in the noise: a step up, but
/// neither past the loudest allowed nor so loud that the microphone, which
/// got up to `mic_peak`, would clip.
fn louder(level_db: f64, mic_peak: f32) -> Option<f64> {
    let headroom = MIC_PEAK_DB - rms_to_db(mic_peak) as f64;
    let step = LOUDER_DB.min(LEVEL_DB.1 - level_db).min(headroom).floor();
    (step >= 1.0).then_some(level_db + step)
}

/// What to know about a measurement with such a microphone.
fn cautions(hearing: &Hearing, with_sub: bool) -> Vec<String> {
    let Hearing::Phone { curve, processed } = hearing else {
        return Vec::new();
    };
    let mut all = Vec::new();
    if curve.is_none() {
        all.push(
            "measured with a phone that doesn't say how its microphone hears: trust the delays \
             and levels more than the EQ"
                .to_string(),
        );
    }
    if with_sub && !curve.as_ref().is_some_and(|c| c.knows_bass()) {
        all.push(
            "a phone hears deep bass more quietly than it is, so the subwoofer's level may come \
             out too high: check it by ear"
                .to_string(),
        );
    }
    if *processed {
        all.push(
            "this phone may change the sound that it records, so the levels may be off by a few dB"
                .to_string(),
        );
    }
    all
}

fn level_dbfs(samples: &[f32]) -> f32 {
    rms_to_db(compute_rms(samples)).max(SILENCE_DB)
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
        self.start_at((0.0, 0.0), audio, speakers, req)
    }

    /// [`Self::start`] with the microphone `at` metres to the right of the
    /// seat and in front of it.
    pub fn start_at(
        self: &Arc<Self>,
        at: (f64, f64),
        audio: AudioEngineHandle,
        speakers: Vec<(String, bool)>,
        req: CalibrationRequest,
    ) -> Result<(), StartError> {
        req.validate().map_err(StartError::Invalid)?;
        if speakers.is_empty() {
            return Err(StartError::Invalid("no speakers to measure".into()));
        }
        let seconds = req.seconds(speakers.len());
        if seconds + 2.0 > MAX_RECORDING_SECONDS as f64 {
            return Err(StartError::Invalid(format!(
                "measuring {} speakers like this takes {:.0} minutes, more than the {} that can be \
                 recorded; use fewer or shorter sweeps",
                speakers.len(),
                (seconds / 60.0).ceil(),
                MAX_RECORDING_SECONDS / 60
            )));
        }
        let ids: Vec<String> = speakers.iter().map(|(id, _)| id.clone()).collect();
        let req = CalibrationRequest {
            speakers: Some(ids.clone()),
            sweep_seconds: Some(req.sweep_seconds()),
            level_db: Some(req.level_db()),
            repeats: Some(req.repeats()),
            ..req
        };
        {
            let mut s = self.status.lock().map_err(|_| StartError::Busy)?;
            if s.running {
                return Err(StartError::Busy);
            }
            *s = CalibrationStatus {
                state: CalibrationPhase::Measuring,
                running: true,
                speakers: ids,
                request: Some(req.clone()),
                run: s.run + 1,
                ..Default::default()
            };
        }
        self.cancel.store(false, Ordering::SeqCst);
        let me = self.clone();
        std::thread::Builder::new()
            .name("audio-ninja-calibration".into())
            .spawn(move || me.run(at, audio, speakers, req))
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
        at: (f64, f64),
        audio: AudioEngineHandle,
        speakers: Vec<(String, bool)>,
        req: CalibrationRequest,
    ) {
        let outcome = self.measure(at, &audio, speakers, &req);
        // Whatever happened, leave the speakers silent.
        let _ = audio.test_tone(None);
        self.update(|s| {
            s.running = false;
            s.current_speaker = None;
            s.step = None;
            s.sweep = None;
            s.mic = None;
            match outcome {
                Ok(()) => {
                    s.state = CalibrationPhase::Done;
                    s.progress = 1.0;
                }
                Err(RunError::Cancelled) => s.state = CalibrationPhase::Cancelled,
                Err(e @ (RunError::Failed(_) | RunError::Noisy(..))) => {
                    let e = match e {
                        RunError::Noisy(e, peak) => {
                            s.louder_db = louder(req.level_db(), peak);
                            e
                        }
                        RunError::Failed(e) => e,
                        RunError::Cancelled => unreachable!(),
                    };
                    warn!("calibration failed: {e}");
                    s.state = CalibrationPhase::Failed;
                    s.error = Some(e);
                }
            }
        });
    }

    fn measure(
        &self,
        at: (f64, f64),
        audio: &AudioEngineHandle,
        speakers: Vec<(String, bool)>,
        req: &CalibrationRequest,
    ) -> Result<(), RunError> {
        let rate = audio.output_rate()?;
        let seq = SweepSequence::new(speakers, req.sweep_seconds(), TAIL_SECONDS, rate)
            .repeated(req.repeats(), NOISE_SECONDS);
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

        let recorder = (self.recorder)(req.input_device.as_deref(), rate, at)?;
        if recorder.sample_rate() != rate {
            return Err(RunError::Failed(format!(
                "the input records at {} Hz, the outputs play at {rate} Hz",
                recorder.sample_rate()
            )));
        }
        let hearing = recorder.hearing();
        info!(
            "calibrating {} speakers at {rate} Hz ({:.1} s)",
            seq.speakers.len(),
            seq.total_frames as f64 / rate as f64
        );
        std::thread::sleep(PRE_ROLL);
        audio.play_signal(plan)?;
        let playing = audio.snapshot();

        let budget = Duration::from_secs_f64(seq.total_frames as f64 / rate as f64)
            + Duration::from_secs(10);
        let deadline = Instant::now() + budget;
        let meter = (METER_SECONDS * rate as f64) as usize;
        let mut analyzer = SequenceAnalyzer::new(seq.clone());
        let mut heard: Vec<f32> = Vec::new();
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                return Err(RunError::Cancelled);
            }
            let Some(m) = audio.snapshot().measurement else {
                return Err(RunError::Failed(
                    "the measurement was interrupted (playback or the test tone took over)".into(),
                ));
            };
            heard.extend(recorder.read_from(heard.len())?);
            let stage = seq.stage_at(m.played_frames);
            let level_db = level_dbfs(&heard[heard.len().saturating_sub(meter)..]);
            self.update(|s| {
                s.progress = PLAY_SHARE * m.played_frames as f32 / m.total_frames.max(1) as f32;
                let (speaker, step, sweep) = match stage {
                    None => (None, None, None),
                    Some(Stage::Noise { speaker }) => {
                        (Some(speaker), Some(CalibrationStep::Noise), None)
                    }
                    Some(Stage::Sweep { speaker, repeat }) => (
                        Some(speaker),
                        Some(CalibrationStep::Sweep),
                        Some(repeat + 1),
                    ),
                    Some(Stage::Check) => (Some(0), Some(CalibrationStep::Check), None),
                };
                s.current_speaker = speaker.map(|i| seq.speakers[i].0.clone());
                s.step = step;
                s.sweep = sweep;
                let listening = step == Some(CalibrationStep::Noise) && heard.len() >= meter;
                s.mic = Some(MicLevel {
                    level_db,
                    noise_db: if listening {
                        Some(level_db)
                    } else {
                        s.mic.and_then(|m| m.noise_db)
                    },
                });
            });
            analyzer
                .advance(&heard)
                .map_err(|e| RunError::measuring(e, &heard))?;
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
            s.step = None;
            s.sweep = None;
            s.mic = None;
        });
        let mut analysis = analyzer
            .finish(&recording)
            .map_err(|e| RunError::measuring(e, &recording))?;
        if let Hearing::Phone { curve: Some(c), .. } = &hearing {
            analysis.measurements.iter_mut().for_each(|m| c.correct(m));
        }
        let with_sub = seq.speakers.iter().any(|(_, is_lfe)| *is_lfe);
        analysis.warnings.extend(cautions(&hearing, with_sub));
        let timing = Timing {
            one_output: playing
                .measurement
                .as_ref()
                .is_some_and(|m| m.output.is_some()),
            speakers: analysis
                .measurements
                .iter()
                .map(|m| TimedSpeaker {
                    id: m.speaker_id.clone(),
                    is_lfe: m.is_lfe,
                    wire: playing.wire_of(&m.speaker_id),
                    arrival_s: m.analysis.direct_s,
                })
                .collect(),
        };
        let corrections = solve_room(&analysis.measurements, rate);
        let results: Vec<SpeakerResult> = corrections
            .into_iter()
            .zip(&analysis.measurements)
            .enumerate()
            .map(|(i, (correction, m))| SpeakerResult {
                correction,
                snr_db: analysis.snr_db[i],
                bands: analysis.bands[i].clone(),
                sweeps_used: analysis.sweeps_used[i],
                response: m.analysis.response.clone(),
            })
            .collect();
        self.update(|s| {
            s.measurements = results.len();
            s.results = results;
            s.drift_ppm = Some(analysis.drift_ppm);
            s.warnings = analysis.warnings;
            s.timing = Some(timing);
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn louder_stays_within_the_limits() {
        let quiet_mic = 0.01;
        assert_eq!(louder(-12.0, quiet_mic), Some(-6.0));
        assert_eq!(louder(-6.0, quiet_mic), Some(-3.0), "the loudest allowed");
        assert_eq!(louder(-3.0, quiet_mic), None);
        // −4.4 dBFS at the microphone leaves room for 3 dB.
        assert_eq!(louder(-12.0, 0.6), Some(-9.0));
        assert_eq!(louder(-12.0, 0.95), None, "it would clip");
        assert_eq!(louder(-12.0, 0.0), Some(-6.0), "it heard nothing at all");
    }
}
