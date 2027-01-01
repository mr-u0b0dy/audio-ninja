// SPDX-License-Identifier: Apache-2.0

//! Less of a steady low hum at one place, by playing its opposite there
//! (experimental, feature `anc`).
//!
//! A fridge or a transformer hums at a few frequencies that hardly change. So
//! it doesn't matter that sound takes long to get from a microphone through
//! the computer to a speaker: the hum will still be the same by then. All that
//! has to be found is how loud each tone has to be played, and with which
//! phase. Anything else (voices, traffic, music) is over by then, which is why
//! this can't do anything about it.
//!
//! 1. **Listen** ([`Hum`]): the steady tones from [`LOWEST_HZ`] to
//!    [`HIGHEST_HZ`] in four seconds of what the microphone at the seat hears.
//! 2. **Measure**: each speaker in turn plays these very tones softly, upside
//!    down and as they were. That tells how loud and how late they arrive.
//! 3. **Cancel**: for each tone one complex number, the anti-noise at the
//!    microphone, follows what is left of the hum (the filtered-x LMS
//!    algorithm for a single frequency).
//!
//! It stops at once when the hum gets louder instead of quieter, when the room
//! does, when the microphone falls silent or when an output changes
//! ([`Stop`]). The output itself takes care that it then fades out, that it
//! never plays over music, and that it is never loud
//! ([`crate::sink::overlay`]).
//!
//! [`Session`] is all of it, on real outputs and a real microphone.

mod canceller;
mod clock;
mod hum;

use std::sync::Arc;

use canceller::Canceller;
pub use canceller::{Stage, Stop, ToneStatus};
use clock::SampleClock;
pub use hum::Hum;
use rustfft::num_complex::Complex64;

use crate::resample::Resampler;
use crate::sink::overlay::{Overlay, FADE_MS};
use crate::AudioBlock;

/// The rate at which the microphone is listened to.
const RATE: u32 = 1000;
/// The hums that it works on.
pub const LOWEST_HZ: f64 = 30.0;
pub const HIGHEST_HZ: f64 = 200.0;
/// At most so many tones at once, the strongest.
pub const MOST_TONES: usize = 3;

/// The microphone or an output is gone when nothing has come from it for so
/// long.
const SILENT_SECONDS: f64 = 0.25;
/// How long an output may take to wake up.
const STARTS_WITHIN_SECONDS: f64 = 5.0;
/// What is queued for an output beyond the fade and two of its buffers.
const SPARE_SECONDS: f64 = 0.04;
/// What is made at a time.
const PIECE_SECONDS: f64 = 0.005;

/// A speaker that may play anti-noise.
#[derive(Clone)]
pub struct Speaker {
    pub output: Arc<Overlay>,
    /// Its channel there.
    pub channel: usize,
}

struct Output {
    overlay: Arc<Overlay>,
    clock: SampleClock,
    /// The last mark, and when that came.
    mark: Option<(u64, f64)>,
    /// The speakers on it: their number, their channel, and how loud each
    /// tone was at the end of the last piece.
    speakers: Vec<(usize, usize, Vec<Complex64>)>,
}

/// From a microphone and some speakers to less of a hum. Open from its start
/// until it says [`Stop`] or is dropped.
pub struct Session {
    origin_ns: i64,
    outputs: Vec<Output>,
    canceller: Canceller,
    resampler: Resampler,
    mic_rate: u32,
    mic_clock: SampleClock,
    /// Samples that came from the microphone, and when the last did.
    heard: u64,
    heard_at: f64,
    /// Samples at [`RATE`] that were listened to.
    listened: u64,
    stopped: Option<Stop>,
}

impl Session {
    /// Times here and in [`Self::step`] are those of
    /// [`crate::sink::SinkShared::heard_at_ns`].
    pub fn new(speakers: &[Speaker], mic_rate: u32, now_ns: i64) -> Self {
        let mut outputs: Vec<Output> = Vec::new();
        for (i, speaker) in speakers.iter().enumerate() {
            let same = |o: &&mut Output| Arc::ptr_eq(&o.overlay, &speaker.output);
            let entry = (i, speaker.channel, Vec::new());
            match outputs.iter_mut().find(same) {
                Some(output) => output.speakers.push(entry),
                None => {
                    speaker.output.open();
                    outputs.push(Output {
                        overlay: speaker.output.clone(),
                        clock: SampleClock::new(speaker.output.rate()),
                        mark: None,
                        speakers: vec![entry],
                    });
                }
            }
        }
        Self {
            origin_ns: now_ns,
            outputs,
            canceller: Canceller::new(speakers.len()),
            resampler: Resampler::new(mic_rate, RATE, 1),
            mic_rate,
            mic_clock: SampleClock::new(mic_rate),
            heard: 0,
            heard_at: 0.0,
            listened: 0,
            stopped: None,
        }
    }

    pub fn stage(&self) -> Stage {
        self.canceller.stage()
    }

    /// The hums it has found.
    pub fn tones(&self) -> Vec<ToneStatus> {
        self.canceller.tones()
    }

    /// Which of the speakers it uses, by their place in the list.
    pub fn used(&self) -> Vec<usize> {
        self.canceller.used()
    }

    /// Call this every few milliseconds with what the microphone has heard
    /// since. Once it has stopped, it stays so.
    pub fn step(&mut self, heard: &[f32], now_ns: i64) -> Option<Stop> {
        if self.stopped.is_none() {
            self.stopped = self.go_on(heard, now_ns);
            if self.stopped.is_some() {
                self.close();
            }
        }
        self.stopped
    }

    fn close(&self) {
        self.outputs.iter().for_each(|o| o.overlay.close());
    }

    fn go_on(&mut self, heard: &[f32], now_ns: i64) -> Option<Stop> {
        let now = (now_ns - self.origin_ns) as f64 / 1e9;
        for output in &mut self.outputs {
            if !output.follow(self.origin_ns, now) {
                return Some(Stop::PathChanged);
            }
        }
        if heard.is_empty() {
            if now - self.heard_at > SILENT_SECONDS {
                return Some(Stop::NoMicrophone);
            }
        } else {
            self.heard += heard.len() as u64;
            self.heard_at = now;
            if !self.mic_clock.at(self.heard, now) {
                return Some(Stop::PathChanged);
            }
            if let Some(stop) = self.listen(heard) {
                return Some(stop);
            }
        }
        self.play(now);
        None
    }

    fn listen(&mut self, heard: &[f32]) -> Option<Stop> {
        let settled = |o: &Output| o.clock.settled();
        let ready = self.mic_clock.settled() && self.outputs.iter().all(settled);
        let block = self.resampler.process(&AudioBlock {
            sample_rate: self.mic_rate,
            channels: vec![heard.to_vec()],
        });
        for x in &block.channels[0] {
            let number = self.listened as f64 * f64::from(self.mic_rate) / f64::from(RATE);
            self.listened += 1;
            let at = self.mic_clock.time(number)?;
            if let Some(stop) = self.canceller.hear(*x, at, ready) {
                return Some(stop);
            }
        }
        None
    }

    /// Give every output enough for a while.
    fn play(&mut self, now: f64) {
        for output in &mut self.outputs {
            let rate = f64::from(output.overlay.rate());
            let seconds = f64::from(FADE_MS) / 1000.0 + SPARE_SECONDS;
            let wanted = (seconds * rate) as usize + 2 * output.overlay.largest_buffer();
            let piece = (PIECE_SECONDS * rate).ceil() as usize;
            let wanted = wanted.min(output.overlay.capacity() - piece);
            while output.overlay.queued() < wanted {
                let first = output.overlay.next_frame();
                let from = output.clock.time(first as f64);
                let to = output.clock.time((first + piece as u64) as f64);
                let samples = match from.zip(to) {
                    Some(times) => output.piece(&self.canceller, piece, times),
                    // It hasn't started yet.
                    None => vec![0.0; piece * output.overlay.channels()],
                };
                output.overlay.push(&samples);
                self.canceller.played(to.unwrap_or(now));
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

impl Output {
    /// See what it has played. False if it doesn't play any more, or jumped.
    fn follow(&mut self, origin_ns: i64, now: f64) -> bool {
        // One from before this session says nothing.
        let mark = self.overlay.mark().filter(|m| m.1 > origin_ns);
        let Some((frame, heard_ns)) = mark else {
            return self.overlay.is_open() && now < STARTS_WITHIN_SECONDS;
        };
        match &mut self.mark {
            Some((last, at)) if *last == frame => {
                return self.overlay.is_open() && now - *at < SILENT_SECONDS;
            }
            mark => *mark = Some((frame, now)),
        }
        let heard_at = (heard_ns - origin_ns) as f64 / 1e9;
        self.overlay.is_open() && self.clock.at(frame, heard_at)
    }

    /// The next `frames` frames, which are heard from the first of `times` to
    /// the second.
    fn piece(&mut self, canceller: &Canceller, frames: usize, times: (f64, f64)) -> Vec<f32> {
        let channels = self.overlay.channels();
        let mut samples = vec![0.0f32; frames * channels];
        let none = Complex64::new(0.0, 0.0);
        for (speaker, channel, last) in &mut self.speakers {
            last.resize(canceller.driven(), none);
            for (tone, was) in last.iter_mut().enumerate() {
                let is = canceller.drive(*speaker, tone, times.1);
                if is == none && *was == none {
                    continue;
                }
                let (turns, hz) = canceller.turns(tone, times.0);
                let share = 1.0 / frames as f64;
                let turn = hz * (times.1 - times.0) * share;
                let turn = Complex64::from_polar(1.0, std::f64::consts::TAU * turn);
                let mut at = Complex64::from_polar(1.0, std::f64::consts::TAU * turns);
                let frames = samples.iter_mut().skip(*channel).step_by(channels);
                for (i, sample) in frames.enumerate() {
                    let drive = *was + (is - *was) * (i as f64 * share);
                    *sample += (drive * at).re as f32;
                    at *= turn;
                }
                *was = is;
            }
        }
        samples
    }
}
