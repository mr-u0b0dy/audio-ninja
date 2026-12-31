// SPDX-License-Identifier: Apache-2.0

//! How noisy the room is while music plays in it, and how much louder the
//! music has to be to stay easy to hear.
//!
//! **Telling the noise from the music.** A microphone hears both. What the
//! speakers were given is known, so [`EchoModel`], an adaptive filter, learns
//! how the room turns that into what arrives at the microphone, and takes it
//! away. What is left is noise, and a little of the music that the model
//! misses. How little is watched too ([`BandNoise::leak`]), so that the music
//! never counts as noise.
//!
//! **Only noise that lasts.** The level that counts is the lowest of the last
//! seconds: a fan has one, a conversation or a door hasn't.
//!
//! **How much louder.** [`RoomListener::needed_db`] asks two questions in each
//! band of hearing. How far has the noise risen over the quietest it ever was?
//! And how far is it from being well below the music? The smaller answer
//! counts: at a low volume in a quiet room nothing has risen, and under loud
//! music a fan does no harm. [`Boost`] then follows slowly, up in seconds and
//! down in tens of seconds.
//!
//! [`RoomFollower`] does all of it, from what was played and what was heard to
//! the boost; [`Reel`] and [`ArrivalClock`] bring the two together in time.
//! [`Lifter`] makes the music louder.
//!
//! No sound is kept or recognised, only levels.

mod follower;
mod timing;

use std::collections::VecDeque;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

pub use follower::{Played, PlayedOn, RoomFollower};
pub use timing::{ArrivalClock, Reel};

use crate::dsp::{Biquad, PeqBand};
use crate::AudioBlock;

/// The rate everything here works at. Nothing above 8 kHz matters to it.
pub const RATE: u32 = 16_000;
/// Samples taken at a time: 16 ms.
pub const BLOCK: usize = 256;
/// Channels of the speakers that are modelled one by one.
pub const MAX_REFERENCES: usize = 16;

const FFT: usize = 2 * BLOCK;
const BINS: usize = BLOCK + 1;
/// Blocks that the model of the room spans: 320 ms.
const PARTS: usize = 20;
/// How fast the model learns, of 1.
const LEARNING: f32 = 0.5;
/// Bands: their edges in Hz, and how much each matters to understanding
/// speech (ANSI S3.5, octave bands).
const BANDS: [(f32, f32, f32); 6] = [
    (177.0, 355.0, 0.062),
    (355.0, 710.0, 0.167),
    (710.0, 1420.0, 0.237),
    (1420.0, 2840.0, 0.265),
    (2840.0, 5680.0, 0.214),
    (5680.0, 7500.0, 0.055),
];
/// Music this far above the noise is easy to hear, dB.
const CLEAR_DB: f32 = 12.0;
/// A room is never quite the same: a rise this small is none, dB.
const NO_RISE_DB: f32 = 3.0;

/// Seconds in one [`BLOCK`].
pub const BLOCK_SECONDS: f32 = BLOCK as f32 / RATE as f32;

/// What is made louder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lift {
    /// The whole sound, as the volume does.
    #[default]
    Everything,
    /// The band that makes speech clear, 1 to 4 kHz.
    Voices,
}

impl Lift {
    /// The filter that lifts voices.
    fn band(gain_db: f32) -> PeqBand {
        PeqBand {
            freq_hz: 2000.0,
            gain_db,
            q: 0.7,
        }
    }

    /// Gain in one of [`BANDS`] while the boost is `db`, as a power.
    fn gain(self, band: usize, db: f32) -> f32 {
        let db = match self {
            Self::Everything => db,
            Self::Voices => {
                let (from, to, _) = BANDS[band];
                let middle = f64::from((from * to).sqrt());
                Self::band(db).response_db(middle, 48_000) as f32
            }
        };
        10f32.powf(db / 10.0)
    }
}

type Room = Vec<Vec<Vec<Complex32>>>;

/// What each speaker's channel sounds like at the microphone.
struct EchoModel {
    forward: Arc<dyn Fft<f32>>,
    backward: Arc<dyn Fft<f32>>,
    scratch: Vec<Complex32>,
    /// The spectra of what was played, by channel, the newest block first.
    played: Vec<VecDeque<Vec<Complex32>>>,
    /// The last block, by channel.
    before: Vec<Vec<f32>>,
    /// The room: by channel and by how many blocks ago.
    room: Room,
    /// One that learns all the time. Noise and voices teach it nonsense, so it
    /// takes the room's place only once it is better.
    trial: Room,
    /// The part that is trimmed next, see [`Self::learn`].
    trim: usize,
    /// The loudest the channels were together, falling slowly.
    loudest: f32,
}

impl EchoModel {
    fn new(references: usize) -> Self {
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(FFT);
        let backward = planner.plan_fft_inverse(FFT);
        let scratch = forward
            .get_inplace_scratch_len()
            .max(backward.get_inplace_scratch_len());
        let silent = || vec![Complex32::default(); BINS];
        Self {
            forward,
            backward,
            scratch: vec![Complex32::default(); scratch],
            played: vec![(0..PARTS).map(|_| silent()).collect(); references],
            before: vec![vec![0.0; BLOCK]; references],
            room: vec![vec![silent(); PARTS]; references],
            trial: vec![vec![silent(); PARTS]; references],
            trim: 0,
            loudest: 0.0,
        }
    }

    /// The spectrum of [`FFT`] real samples.
    fn spectrum(&mut self, samples: impl Iterator<Item = f32>) -> Vec<Complex32> {
        let mut x: Vec<Complex32> = samples.map(|s| Complex32::new(s, 0.0)).collect();
        debug_assert_eq!(x.len(), FFT);
        self.forward.process_with_scratch(&mut x, &mut self.scratch);
        x.truncate(BINS);
        x
    }

    fn samples(&mut self, spectrum: &[Complex32]) -> Vec<f32> {
        let mut x = spectrum.to_vec();
        x.extend((1..BLOCK).rev().map(|i| spectrum[i].conj()));
        self.backward
            .process_with_scratch(&mut x, &mut self.scratch);
        x.iter().map(|c| c.re / FFT as f32).collect()
    }

    /// What the microphone should hear while the speakers play `played`, and
    /// what it should as the trial has it.
    fn expect(&mut self, played: &[Vec<f32>]) -> [Vec<f32>; 2] {
        for (c, now) in played.iter().enumerate().take(self.played.len()) {
            let before = std::mem::replace(&mut self.before[c], now.clone());
            let x = self.spectrum(before.into_iter().chain(now.iter().copied()));
            self.played[c].pop_back();
            self.played[c].push_front(x);
        }
        [&self.room, &self.trial]
            .map(|room| {
                let mut heard = vec![Complex32::default(); BINS];
                let parts = self.played.iter().flatten().zip(room.iter().flatten());
                for (x, w) in parts {
                    for (h, (x, w)) in heard.iter_mut().zip(x.iter().zip(w)) {
                        *h += x * w;
                    }
                }
                heard
            })
            .map(|heard| self.samples(&heard).split_off(BLOCK))
    }

    fn keep_trial(&mut self) {
        self.room.clone_from(&self.trial);
    }

    fn drop_trial(&mut self) {
        self.trial.clone_from(&self.room);
    }

    /// Teach the trial what the microphone heard beyond what it expected.
    fn learn(&mut self, missed: &[f32]) {
        let silence = std::iter::repeat_n(0.0, BLOCK);
        let missed = self.spectrum(silence.chain(missed.iter().copied()));
        let mut power = vec![0.0f32; BINS];
        for x in self.played.iter().flatten() {
            for (p, x) in power.iter_mut().zip(x) {
                *p += x.norm_sqr();
            }
        }
        let loudest = power.iter().copied().fold(0.0, f32::max);
        self.loudest = loudest.max(self.loudest * 0.9995);
        if self.loudest <= 0.0 {
            return;
        }
        // Quiet bins teach little, and noise would teach them nonsense.
        let floor = self.loudest * 1e-5 + 1e-9;
        let step: Vec<Complex32> = missed
            .iter()
            .zip(&power)
            .map(|(e, p)| e * (LEARNING / (p + floor)))
            .collect();
        for (played, room) in self.played.iter().zip(&mut self.trial) {
            for (x, w) in played.iter().zip(room) {
                for ((w, x), s) in w.iter_mut().zip(x).zip(&step) {
                    *w += x.conj() * s;
                }
            }
        }
        // A part should only reach from its block into the next. Bringing one
        // part after the other back to that is enough.
        self.trim = (self.trim + 1) % PARTS;
        for c in 0..self.trial.len() {
            let part = std::mem::take(&mut self.trial[c][self.trim]);
            let mut reach = self.samples(&part);
            reach[BLOCK..].fill(0.0);
            self.trial[c][self.trim] = self.spectrum(reach.into_iter());
        }
    }
}

/// Power in each band.
type Bands = [f32; BANDS.len()];

/// The levels of one sound over time.
struct Meter {
    forward: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    before: Vec<f32>,
}

impl Meter {
    fn new() -> Self {
        Self {
            forward: FftPlanner::new().plan_fft_forward(FFT),
            window: (0..FFT)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
                .collect(),
            before: vec![0.0; BLOCK],
        }
    }

    fn measure(&mut self, now: &[f32]) -> Bands {
        let samples = self.before.iter().chain(now);
        let mut x: Vec<Complex32> = samples
            .zip(&self.window)
            .map(|(s, w)| Complex32::new(s * w, 0.0))
            .collect();
        self.before.copy_from_slice(now);
        self.forward.process(&mut x);
        let hz = RATE as f32 / FFT as f32;
        // Of a sound's mean square: the window lets 3/8 of it through.
        let scale = 2.0 / (FFT as f32 * FFT as f32 * 0.375);
        BANDS.map(|(from, to, _)| {
            let bins = (from / hz).round() as usize..(to / hz).round() as usize;
            x[bins].iter().map(|c| c.norm_sqr()).sum::<f32>() * scale
        })
    }
}

/// Blocks in one of the steps that the lowest level is kept for, and steps:
/// 4 s together.
const STEP_BLOCKS: usize = 31;
const STEPS: usize = 8;
/// Weight of a new block in a level: 0.15 s.
const SMOOTHING: f32 = 0.1;
/// The lowest of many levels of a steady noise is this far below its mean.
const LOWEST_IS_LOW: f32 = 1.5;
/// Weight of a new block in what the music is like: half a minute.
const MUSIC_SMOOTHING: f32 = 0.0005;
/// Music this far below its own mean is a pause, and says nothing of it.
const PAUSE: f32 = 0.01;
/// The least of the music that is taken to be left over.
const LEAST_LEAK: f32 = 1e-4;
/// The most, before the model has learnt anything.
const MOST_LEAK: f32 = 0.1;
/// How much a leak grows back in a block, in case the room has changed: 1 dB
/// in a minute.
const LEAK_GROWTH: f32 = 1.000_06;

/// What is known about one band.
#[derive(Clone)]
struct BandNoise {
    /// What is left when the music is taken away, and that music.
    left: f32,
    music: f32,
    /// Share of the music that is still in `left`: the smallest ever seen.
    leak: f32,
    /// The lowest noise of this step and of the ones before.
    step: f32,
    steps: VecDeque<f32>,
    noise: Option<f32>,
    quiet: Option<f32>,
    /// The music at full volume, as the microphone hears it.
    usual_music: Option<f32>,
}

impl BandNoise {
    fn new() -> Self {
        Self {
            left: 0.0,
            music: 0.0,
            leak: MOST_LEAK,
            step: f32::INFINITY,
            steps: VecDeque::new(),
            noise: None,
            quiet: None,
            usual_music: None,
        }
    }

    fn follow(&mut self, left: f32, music: f32, gain: f32, step_ends: bool) {
        self.left += SMOOTHING * (left - self.left);
        self.music += SMOOTHING * (music - self.music);
        if self.music > 0.0 {
            let share = self.left / self.music;
            self.leak = (self.leak * LEAK_GROWTH)
                .min(share)
                .clamp(LEAST_LEAK, MOST_LEAK);
        }
        // Under loud music the leftovers hide the noise. Then `left` only says
        // that there isn't more than that.
        let leftover = self.leak * self.music;
        let heard = if self.left > 4.0 * leftover {
            self.left - leftover
        } else {
            self.left.min(self.noise.unwrap_or(f32::INFINITY))
        };
        self.step = self.step.min(heard);
        if step_ends {
            if self.steps.len() == STEPS {
                self.steps.pop_front();
            }
            self.steps
                .push_back(std::mem::replace(&mut self.step, f32::INFINITY));
            let lowest = self.steps.iter().copied().fold(f32::INFINITY, f32::min);
            let noise = (lowest * LOWEST_IS_LOW).max(1e-12);
            self.noise = Some(noise);
            self.quiet = Some(self.quiet.map_or(noise, |q| q.min(noise)));
        }
        if gain > 0.0 && music > 0.0 {
            let music = music / gain;
            let usual = self.usual_music.get_or_insert(music);
            if music > *usual * PAUSE {
                *usual += MUSIC_SMOOTHING * (music - *usual);
            }
        }
    }
}

/// What the room sounds like now, for people to read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomLevels {
    /// How much louder the noise is than the quietest it was, dB.
    pub risen_db: f32,
    /// How far the music is above the noise without any boost, dB.
    pub music_above_db: Option<f32>,
}

/// Listens to a room in which something plays.
pub struct RoomListener {
    model: EchoModel,
    /// Of the model and its trial: what each leaves, and the music it takes
    /// away.
    meters: [[Meter; 2]; 2],
    /// What each has left lately.
    left: [Bands; 2],
    bands: Vec<BandNoise>,
    blocks: usize,
    volume: f32,
    steps: usize,
    /// How much better the model got lately, dB.
    gained: f32,
}

/// A trial is kept when it leaves this much less than the model, and dropped
/// when it leaves this much more.
const BETTER_DB: f32 = 0.5;
const WORSE_DB: f32 = 6.0;
/// A model that got this much better lately didn't know the room: a microphone
/// was moved, or a door opened. Until that is over its errors say nothing.
const RELEARNING_DB: f32 = 4.0;
/// Leaving this much less than the music, a model knows the room, and only gets
/// to know the music better.
const KNOWN_DB: f32 = 15.0;
/// What is left of a gain after each block: it counts for some 3 s.
const GAIN_FADES: f32 = 0.995;
/// Until the model has seen this many blocks, its errors look like noise.
const LEARNING_BLOCKS: usize = 190;

impl RoomListener {
    /// For what is played on up to [`MAX_REFERENCES`] channels.
    pub fn new(references: usize) -> Self {
        Self {
            model: EchoModel::new(references.min(MAX_REFERENCES)),
            meters: std::array::from_fn(|_| [Meter::new(), Meter::new()]),
            left: [[0.0; BANDS.len()]; 2],
            bands: vec![BandNoise::new(); BANDS.len()],
            blocks: 0,
            volume: 0.0,
            steps: 0,
            gained: 0.0,
        }
    }

    /// The microphone was away, or something else plays the music now. The
    /// model learns that first; how quiet the room can be stays known.
    pub fn restart(&mut self, references: usize) {
        if references.min(MAX_REFERENCES) != self.references() {
            self.model = EchoModel::new(references.min(MAX_REFERENCES));
            for b in &mut self.bands {
                b.leak = MOST_LEAK;
                b.usual_music = None;
            }
        }
        self.blocks = 0;
        self.gained = 0.0;
        self.forget_steps();
    }

    fn forget_steps(&mut self) {
        self.steps = 0;
        for b in &mut self.bands {
            b.step = f32::INFINITY;
            b.steps.clear();
        }
    }

    /// Enough was heard to say anything.
    pub fn ready(&self) -> bool {
        self.steps >= STEPS
    }

    pub fn references(&self) -> usize {
        self.model.played.len()
    }

    /// One [`BLOCK`] of the microphone, and of what each channel played at that
    /// time: the model finds how long the sound took, up to 0.3 s. `volume` and
    /// the boost, in dB, are in what was played.
    pub fn listen(&mut self, heard: &[f32], played: &[Vec<f32>], volume: f32, boost: (Lift, f32)) {
        let expected = self.model.expect(played);
        let missed = expected
            .each_ref()
            .map(|e| -> Vec<f32> { heard.iter().zip(e).map(|(h, e)| h - e).collect() });
        let levels: [[Bands; 2]; 2] = std::array::from_fn(|m| {
            let [left, music] = &mut self.meters[m];
            [left.measure(&missed[m]), music.measure(&expected[m])]
        });
        self.model.learn(&missed[1]);
        for (sum, [left, _]) in self.left.iter_mut().zip(&levels) {
            for (sum, left) in sum.iter_mut().zip(left) {
                *sum += SMOOTHING * (left - *sum);
            }
        }
        self.volume = volume;
        self.blocks += 1;
        if self.blocks < LEARNING_BLOCKS {
            self.model.keep_trial();
            return;
        }
        self.choose();
        if self.gained > RELEARNING_DB {
            self.forget_steps();
            return;
        }
        let step_ends = self.blocks.is_multiple_of(STEP_BLOCKS);
        self.steps += usize::from(step_ends);
        let (lift, boost) = boost;
        for (i, b) in self.bands.iter_mut().enumerate() {
            let gain = volume * volume * lift.gain(i, boost);
            let best = usize::from(self.left[1][i] < self.left[0][i]);
            let [left, music] = &levels[best];
            b.follow(left[i], music[i], gain, step_ends);
        }
    }

    /// Whichever leaves less knows the room better.
    fn choose(&mut self) {
        let score = |left: &Bands| -> f32 {
            let bands = left.iter().zip(BANDS);
            bands.map(|(left, (_, _, weight))| weight * db(*left)).sum()
        };
        let better = score(&self.left[0]) - score(&self.left[1]);
        self.gained *= GAIN_FADES;
        if better > BETTER_DB {
            let music = std::array::from_fn(|i| self.bands[i].music);
            if score(&music) - score(&self.left[0]) < KNOWN_DB {
                self.gained += better;
            }
            // From here on they are the same.
            self.left[0] = self.left[1];
            self.model.keep_trial();
        } else if better < -WORSE_DB {
            self.model.drop_trial();
        }
    }

    /// By how much the music has to be louder at this volume, dB. `None` until
    /// enough was heard.
    pub fn needed_db(&self) -> Option<f32> {
        if !self.ready() {
            return None;
        }
        let mut needed = 0.0;
        let mut weights = 0.0;
        for (b, (_, _, weight)) in self.bands.iter().zip(BANDS) {
            let (Some(noise), Some(quiet)) = (b.noise, b.quiet) else {
                return None;
            };
            let music = b.usual_music.unwrap_or(0.0) * self.volume * self.volume;
            let short = CLEAR_DB - db(music / noise);
            let risen = db(noise / quiet) - NO_RISE_DB;
            needed += weight * risen.min(short).max(0.0);
            weights += weight;
        }
        Some(needed / weights)
    }

    pub fn levels(&self) -> Option<RoomLevels> {
        if !self.ready() {
            return None;
        }
        let sum = |of: &dyn Fn(&BandNoise) -> Option<f32>| -> Option<f32> {
            let bands = self.bands.iter().zip(BANDS);
            bands.map(|(b, (_, _, weight))| Some(weight * of(b)?)).sum()
        };
        let volume = self.volume * self.volume;
        Some(RoomLevels {
            risen_db: sum(&|b| Some(db(b.noise? / b.quiet?)))?,
            music_above_db: sum(&|b| Some(db(b.usual_music? * volume / b.noise?))),
        })
    }
}

fn db(ratio: f32) -> f32 {
    10.0 * ratio.max(1e-12).log10()
}

/// Follows what is needed, slowly.
#[derive(Clone, Debug, Default)]
pub struct Boost {
    db: f32,
    moving: bool,
}

/// dB per second, up and down.
const RISE: f32 = 1.0;
const FALL: f32 = 0.2;
/// Smaller differences are left alone, so that nothing moves for nothing.
const DEADBAND_DB: f32 = 2.0;

impl Boost {
    /// Move towards `needed` for `seconds`, up to `most` dB.
    pub fn follow(&mut self, needed: f32, seconds: f32, most: f32) -> f32 {
        let target = needed.clamp(0.0, most);
        let off = target - self.db;
        // Small needs are none; close enough to a limit is not.
        let there = off.abs() < 0.05;
        self.moving = !there && (self.moving || off.abs() >= DEADBAND_DB || target == 0.0);
        if self.moving {
            self.db += off.clamp(-FALL * seconds, RISE * seconds);
        }
        self.db = self.db.clamp(0.0, most);
        self.db
    }

    pub fn db(&self) -> f32 {
        self.db
    }
}

/// Makes the music louder, without a click when that changes.
#[derive(Clone, Debug, Default)]
pub struct Lifter {
    lift: Lift,
    /// Where it is and where it goes, dB.
    now: f32,
    to: f32,
    filters: Vec<Biquad>,
    rate: u32,
}

/// The most the voices' filter moves in a block, dB.
const FILTER_STEP_DB: f32 = 0.5;

impl Lifter {
    pub fn set(&mut self, lift: Lift, db: f32) {
        if lift != self.lift {
            self.lift = lift;
            self.now = 0.0;
        }
        self.to = db.max(0.0);
    }

    /// The gain to put on the volume, and how much louder `block` got, dB.
    /// `volume` is the gain it gets after this, of 1: what the limiter let
    /// through is never brought above full scale.
    pub fn process(&mut self, block: &mut AudioBlock, volume: f32) -> (f32, f32) {
        let room = if volume > 0.0 {
            (-20.0 * volume.log10()).max(0.0)
        } else {
            0.0
        };
        let to = self.to.min(room);
        if self.lift == Lift::Everything {
            self.now = to;
            return (10f32.powf(to / 20.0), to);
        }
        if to == 0.0 && self.now == 0.0 {
            self.filters.clear();
            return (1.0, 0.0);
        }
        self.now += (to - self.now).clamp(-FILTER_STEP_DB, FILTER_STEP_DB);
        if self.filters.len() != block.channels.len() || self.rate != block.sample_rate {
            self.rate = block.sample_rate;
            self.filters = vec![Biquad::new([1.0, 0.0, 0.0, 0.0, 0.0]); block.channels.len()];
        }
        let coefficients = Lift::band(self.now).coefficients(self.rate);
        for (filter, channel) in self.filters.iter_mut().zip(&mut block.channels) {
            filter.set_coefficients(coefficients);
            channel.iter_mut().for_each(|x| *x = filter.process(*x));
            filter.flush_tiny();
        }
        (1.0, self.now)
    }
}
