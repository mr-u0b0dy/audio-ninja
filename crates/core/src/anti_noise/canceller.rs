// SPDX-License-Identifier: Apache-2.0

//! What to play so that a hum gets quieter at the microphone. No devices and
//! no clock of its own here: samples and times go in, amplitudes come out.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use rustfft::num_complex::Complex64;

use super::hum::{self, Hum};
use super::{HIGHEST_HZ, LOWEST_HZ, RATE};
use crate::sink::overlay::MOST;

/// Why it has stopped. It is silent then, and has to start anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// It made the hum louder.
    Diverged,
    /// It didn't make the hum quieter.
    NoUse,
    /// The speakers are too weak for it, or the microphone doesn't hear them.
    TooWeak,
    /// The room was too restless to measure the speakers.
    Restless,
    /// The hum or the room has become louder.
    Louder,
    /// The hum is over.
    Gone,
    /// No more sound comes from the microphone.
    NoMicrophone,
    /// An output was closed, plays something else, or lost sound.
    PathChanged,
}

impl Stop {
    /// It was the anti-noise that didn't work, not something else that changed.
    pub fn is_failure(self) -> bool {
        matches!(
            self,
            Self::Diverged | Self::NoUse | Self::TooWeak | Self::Restless
        )
    }
}

/// What it does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Looking for a hum.
    Listening,
    /// Finding out how the speakers sound at the microphone.
    Measuring,
    Cancelling,
}

/// A hum that it works on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneStatus {
    pub hz: f64,
    /// Amplitude at the microphone before, and now.
    pub before: f64,
    pub now: f64,
}

/// How long an error is averaged for, in seconds, twice in a row.
const SMOOTHING: f64 = 0.1;
/// How much of the error is put right in a second. All the delays together are
/// about half a second, so this is well on the safe side.
const SPEED: f64 = 0.8;
/// How often it is put right, and looked at, in samples.
const STEP: usize = 50;
const STEP_SECONDS: f64 = STEP as f64 / RATE as f64;
/// How often the frequency is put right, in seconds, and how much of it.
const TUNED_EVERY: f64 = 0.5;
const TUNING: f64 = 0.5;

/// The anti-noise at the microphone is at most this much louder than the hum
/// was: 3 dB.
const MOST_ABOVE: f64 = 1.41;
/// A hum this much louder than before ends it at once (3 dB), and one that is
/// 1 dB louder after [`PATIENCE`].
const MUCH_LOUDER: f64 = 1.41;
const LOUDER: f64 = 1.12;
const PATIENCE: f64 = 1.5;
/// The hum by itself may get this much louder, 6 dB.
const HUM_LOUDER: f64 = 2.0;
/// All that is heard below 250 Hz may get this much louder than before, 6 dB.
const ROOM_LOUDER: f64 = 2.0;
/// 3 dB less is the least that is worth it, within this many seconds.
const WORTH_IT: f64 = 0.71;
const NO_USE_AFTER: f64 = 10.0;
/// Anti-noise and hum below these shares of what there was, for so long: the
/// hum is over.
const OVER: (f64, f64) = (0.15, 0.3);
const OVER_AFTER: f64 = 5.0;

/// Each speaker plays the hum's own frequency softly, then upside down, then
/// as before, for so many seconds each. The difference is the speaker's part.
/// The first half of each is for the sound to get there and settle.
const TURN_SECONDS: f64 = 0.9;
const SETTLING: f64 = 0.45;
/// The softest and loudest it is measured with, of full scale.
const SOFTEST: f64 = 0.001;
const LOUDEST: f64 = 0.05;
/// So loud against the hum is good to measure with, and this is enough.
const AIM: f64 = 0.5;
const ENOUGH: f64 = 0.2;
const ROUNDS: usize = 6;
/// A speaker this much weaker than the best at the microphone isn't used.
const WORTH_USING: f64 = 0.25;

/// A phase that moves on at a frequency that changes now and then.
struct Phase(VecDeque<(f64, f64, f64)>);

impl Phase {
    fn new(at: f64, hz: f64) -> Self {
        Self(VecDeque::from([(at, 0.0, hz)]))
    }

    fn piece(&self, at: f64) -> (f64, f64, f64) {
        let started = self.0.iter().rev().find(|p| p.0 <= at);
        *started.unwrap_or(&self.0[0])
    }

    /// In turns.
    fn at(&self, at: f64) -> f64 {
        let (from, phase, hz) = self.piece(at);
        phase + hz * (at - from)
    }

    fn hz(&self) -> f64 {
        self.0.back().map_or(0.0, |p| p.2)
    }

    /// Go on at `hz` from `at` on, which is later than all that was asked for.
    fn change(&mut self, at: f64, hz: f64) {
        let phase = self.at(at).fract();
        self.0.push_back((at, phase, hz));
        if self.0.len() > 8 {
            self.0.pop_front();
        }
    }
}

struct Tone {
    hum: Hum,
    phase: Phase,
    /// What the microphone hears of it, smoothed once and twice.
    smoothed: [Complex64; 2],
    /// How each speaker arrives at the microphone. Zero if it isn't used.
    paths: Vec<Complex64>,
    /// The sum of their squares.
    strength: f64,
    /// How loud it is measured with.
    probe: f64,
    /// The anti-noise as it should arrive at the microphone, and its limit.
    anti: Complex64,
    most: f64,
    /// The hum by itself, since it was last looked at how fast it turns.
    turning: VecDeque<Complex64>,
    louder_for: f64,
    useless_for: f64,
    over_for: f64,
    given_up: bool,
}

impl Tone {
    fn new(hum: Hum, now: f64, speakers: usize) -> Self {
        let none = Complex64::new(0.0, 0.0);
        Self {
            hum,
            phase: Phase::new(now, hum.hz),
            smoothed: [none; 2],
            paths: vec![none; speakers],
            strength: 0.0,
            probe: SOFTEST,
            anti: none,
            most: 0.0,
            turning: VecDeque::new(),
            louder_for: 0.0,
            useless_for: 0.0,
            over_for: 0.0,
            given_up: false,
        }
    }

    fn hear(&mut self, x: f64, at: f64) {
        let share = 1.0 / (SMOOTHING * f64::from(RATE));
        let turned = Complex64::from_polar(2.0 * x, -TAU * self.phase.at(at).fract());
        let [once, twice] = &mut self.smoothed;
        *once += (turned - *once) * share;
        *twice += (*once - *twice) * share;
    }

    /// Amplitude and phase of what the microphone hears of it now.
    fn heard(&self) -> Complex64 {
        self.smoothed[1]
    }

    /// Take a step towards less of it. `from`: when the speakers can play
    /// something new.
    fn step(&mut self, from: f64) -> Option<Stop> {
        let (heard, before) = (self.heard(), self.hum.amplitude);
        let count = |seconds: &mut f64, yes: bool| {
            *seconds = if yes { *seconds + STEP_SECONDS } else { 0.0 };
            *seconds
        };
        let louder = !self.given_up && heard.norm() > LOUDER * before;
        if heard.norm() > MUCH_LOUDER * before || count(&mut self.louder_for, louder) > PATIENCE {
            return Some(Stop::Diverged);
        }
        if self.given_up {
            self.anti *= 0.8;
            return None;
        }
        // What there would be without the anti-noise, if the speakers still
        // arrive as they were measured.
        let hum = heard - self.anti;
        if hum.norm() > HUM_LOUDER * before {
            return Some(Stop::Louder);
        }
        let over = self.anti.norm() < OVER.0 * before && heard.norm() < OVER.1 * before;
        if count(&mut self.over_for, over) > OVER_AFTER {
            return Some(Stop::Gone);
        }
        if count(&mut self.useless_for, heard.norm() > WORTH_IT * before) > NO_USE_AFTER {
            self.given_up = true;
            return None;
        }

        self.anti -= heard * SPEED * STEP_SECONDS;
        let loud = self.anti.norm();
        if loud > self.most {
            self.anti *= self.most / loud;
        }

        // A hum that keeps turning has another frequency by now.
        self.turning.push_back(hum);
        if self.turning.len() as f64 * STEP_SECONDS > TUNED_EVERY {
            let then = self.turning[0];
            self.turning.clear();
            if then.norm().min(hum.norm()) > 0.5 * before {
                let off = (hum * then.conj()).arg() / TAU / TUNED_EVERY;
                let hz = self.phase.hz() + TUNING * off;
                let hz = hz.clamp(self.hum.hz - 0.5, self.hum.hz + 0.5);
                self.phase.change(from, hz);
            }
        }
        None
    }
}

/// Where the measuring of one speaker is.
struct Probe {
    speaker: usize,
    round: usize,
    from: f64,
}

enum Doing {
    Listening,
    Measuring(Probe),
    Cancelling { from: f64 },
}

/// Finds a hum, measures how the speakers arrive at the microphone at its
/// frequency, and then plays its opposite.
pub(super) struct Canceller {
    speakers: usize,
    doing: Doing,
    tones: Vec<Tone>,
    /// The last seconds: when each sample was heard, and the sample.
    recent: VecDeque<(f64, f32)>,
    /// What is below the hums is taken out, then the power smoothed.
    rumble: [f64; 2],
    power: f64,
    /// The loudest that the room was while it listened, as an amplitude.
    usual: f64,
    samples: usize,
    /// Until when the speakers have been given something.
    played_to: f64,
}

impl Canceller {
    pub fn new(speakers: usize) -> Self {
        Self {
            speakers,
            doing: Doing::Listening,
            tones: Vec::new(),
            recent: VecDeque::new(),
            rumble: [0.0; 2],
            power: 0.0,
            usual: 0.0,
            samples: 0,
            played_to: 0.0,
        }
    }

    pub fn stage(&self) -> Stage {
        match self.doing {
            Doing::Listening => Stage::Listening,
            Doing::Measuring(_) => Stage::Measuring,
            Doing::Cancelling { .. } => Stage::Cancelling,
        }
    }

    pub fn tones(&self) -> Vec<ToneStatus> {
        let status = |t: &Tone| ToneStatus {
            hz: t.phase.hz(),
            before: t.hum.amplitude,
            now: t.heard().norm(),
        };
        self.tones
            .iter()
            .filter(|t| !t.given_up)
            .map(status)
            .collect()
    }

    /// The speakers that are used.
    pub fn used(&self) -> Vec<usize> {
        let used = |s: &usize| self.tones.iter().any(|t| t.paths[*s].norm() > 0.0);
        (0..self.speakers).filter(used).collect()
    }

    /// The microphone has heard `x` at `at`, in seconds, at [`RATE`].
    /// `ready`: the times are good.
    pub fn hear(&mut self, x: f32, at: f64, ready: bool) -> Option<Stop> {
        self.recent.push_back((at, x));
        if self.recent.len() > hum::WINDOW {
            self.recent.pop_front();
        }
        let mut high = f64::from(x);
        for low in &mut self.rumble {
            *low += (high - *low) * (TAU * LOWEST_HZ / 2.0 / f64::from(RATE));
            high -= *low;
        }
        self.power += (high * high - self.power) / (0.125 * f64::from(RATE));
        for tone in &mut self.tones {
            tone.hear(f64::from(x), at);
        }
        self.samples += 1;
        if !self.samples.is_multiple_of(STEP) {
            return None;
        }

        let level = self.power.sqrt();
        match &self.doing {
            Doing::Listening => {
                // Only what it heard in the last seconds counts.
                let fading = (-STEP_SECONDS / 4.0).exp();
                self.usual = (self.usual * fading).max(level);
                if ready && self.samples.is_multiple_of(500) {
                    self.look();
                }
                return None;
            }
            _ if level > ROOM_LOUDER * self.usual => return Some(Stop::Louder),
            Doing::Measuring(probe) => {
                if at >= probe.from + 3.0 * TURN_SECONDS {
                    return self.measured();
                }
            }
            Doing::Cancelling { from } => {
                if at >= from + SETTLING {
                    let next = self.played_to;
                    let stops = self.tones.iter_mut().filter_map(|t| t.step(next));
                    let stops: Vec<Stop> = stops.collect();
                    let gone = |s: &&Stop| **s != Stop::Gone;
                    if let Some(stop) = stops.iter().find(gone) {
                        return Some(*stop);
                    }
                    let working = self.tones.iter().filter(|t| !t.given_up).count();
                    if working == 0 {
                        return Some(Stop::NoUse);
                    }
                    if stops.len() == working {
                        return Some(Stop::Gone);
                    }
                }
            }
        }
        None
    }

    fn look(&mut self) {
        if self.recent.len() < hum::WINDOW {
            return;
        }
        let samples: Vec<f32> = self.recent.iter().map(|s| s.1).collect();
        let now = self.recent.back().map_or(0.0, |s| s.0);
        let hums = hum::find(&samples);
        if hums.is_empty() {
            return;
        }
        let tone = |hum| Tone::new(hum, now, self.speakers);
        self.tones = hums.into_iter().map(tone).collect();
        self.probe(0, 0);
    }

    fn probe(&mut self, speaker: usize, round: usize) {
        self.doing = Doing::Measuring(Probe {
            speaker,
            round,
            from: self.played_to + 0.02,
        });
    }

    /// A round of measuring is over.
    fn measured(&mut self) -> Option<Stop> {
        let Doing::Measuring(Probe {
            speaker,
            round,
            from,
        }) = self.doing
        else {
            return None;
        };
        let mut again = false;
        for tone in &mut self.tones {
            let turn = |i: i32| {
                let from = from + f64::from(i) * TURN_SECONDS + SETTLING;
                average(&self.recent, &tone.phase, from, TURN_SECONDS - SETTLING)
            };
            let [first, second, third] = [turn(0), turn(1), turn(2)];
            let part = (first - second * 2.0 + third) / 4.0;
            let before = tone.hum.amplitude;
            // The first and the last were the same sound.
            let doubt = (first - third).norm() / 4.0;
            let clear = part.norm() >= ENOUGH * before && doubt < part.norm() / 2.0;
            if clear || (tone.probe >= LOUDEST && doubt < before / 4.0) {
                tone.paths[speaker] = part / tone.probe;
            } else {
                again = true;
            }
            if !clear {
                let louder = (AIM * before / part.norm().max(1e-9)).clamp(1.0, 6.0);
                // What is unclear at once isn't made clear by being loud.
                let louder = if doubt > before / 4.0 { 1.0 } else { louder };
                tone.probe = (tone.probe * louder).min(LOUDEST);
            }
        }
        if again && round + 1 == ROUNDS {
            return Some(Stop::Restless);
        }
        if again {
            self.probe(speaker, round + 1);
        } else if speaker + 1 < self.speakers {
            for tone in &mut self.tones {
                // The next one is about as loud.
                tone.probe = (tone.probe / 2.0).max(SOFTEST);
            }
            self.probe(speaker + 1, 0);
        } else {
            return self.start();
        }
        None
    }

    /// All speakers are measured: choose, and begin.
    fn start(&mut self) -> Option<Stop> {
        let share = f64::from(MOST) * 0.8 / self.tones.len() as f64;
        self.tones.retain_mut(|tone| {
            let best = tone.paths.iter().map(|p| p.norm()).fold(0.0, f64::max);
            for path in &mut tone.paths {
                if path.norm() < WORTH_USING * best {
                    *path = Complex64::new(0.0, 0.0);
                }
            }
            tone.strength = tone.paths.iter().map(|p| p.norm_sqr()).sum();
            if best <= 0.0 {
                return false;
            }
            // As loud as the best speaker may play.
            let reach = share * tone.strength / best;
            tone.most = reach.min(MOST_ABOVE * tone.hum.amplitude);
            reach >= (1.0 - WORTH_IT) * tone.hum.amplitude
        });
        if self.tones.is_empty() {
            return Some(Stop::TooWeak);
        }
        self.doing = Doing::Cancelling {
            from: self.played_to,
        };
        None
    }

    /// How loud `speaker` is to play each tone at `at`, as amplitude and
    /// phase against [`Self::turns`].
    pub fn drive(&self, speaker: usize, tone: usize, at: f64) -> Complex64 {
        let tone = &self.tones[tone];
        match &self.doing {
            Doing::Measuring(probe) if probe.speaker == speaker => {
                Complex64::new(tone.probe * turns_over(at - probe.from), 0.0)
            }
            Doing::Cancelling { .. } if tone.strength > 0.0 => {
                tone.anti * tone.paths[speaker].conj() / tone.strength
            }
            _ => Complex64::new(0.0, 0.0),
        }
    }

    /// Number of tones that it drives.
    pub fn driven(&self) -> usize {
        self.tones.len()
    }

    /// The phase of a tone at `at`, in turns, and its frequency.
    pub fn turns(&self, tone: usize, at: f64) -> (f64, f64) {
        let phase = &self.tones[tone].phase;
        (phase.at(at).fract(), phase.piece(at).2)
    }

    /// The speakers have something to play until `at`.
    pub fn played(&mut self, at: f64) {
        self.played_to = self.played_to.max(at);
    }
}

/// What a speaker plays while it is measured, `at` seconds after that began:
/// 1, then −1, then 1, with soft edges.
fn turns_over(at: f64) -> f64 {
    const EDGE: f64 = 0.05;
    let value = |turn: i64| match turn {
        0 | 2 => 1.0,
        1 => -1.0,
        _ => 0.0,
    };
    let turn = (at / TURN_SECONDS).floor();
    let into = at - turn * TURN_SECONDS;
    let (was, is) = (value(turn as i64 - 1), value(turn as i64));
    let share = (into / EDGE).min(1.0);
    was + (is - was) * (0.5 - 0.5 * (share * TAU / 2.0).cos())
}

/// The tone in `recent` from `from` on, for `length` seconds.
fn average(recent: &VecDeque<(f64, f32)>, phase: &Phase, from: f64, length: f64) -> Complex64 {
    let first = recent.partition_point(|s| s.0 < from);
    let (mut sum, mut weights) = (Complex64::new(0.0, 0.0), 0.0);
    for (at, x) in recent.range(first..) {
        let into = (at - from) / length;
        if into >= 1.0 {
            break;
        }
        let weight = 0.5 - 0.5 * (TAU * into).cos();
        let turned = Complex64::from_polar(2.0 * f64::from(*x), -TAU * phase.at(*at).fract());
        sum += turned * weight;
        weights += weight;
    }
    sum / f64::max(weights, 1.0)
}

const _: () = assert!(HIGHEST_HZ < RATE as f64 / 2.0);
