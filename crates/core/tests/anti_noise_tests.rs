// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "anc")]

//! Anti-noise in calculated rooms: speakers with echoes, a microphone, and
//! devices whose clocks don't agree and whose sound arrives late by turns.
//! Nothing here runs in real time.

use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::Arc;

use audio_ninja::anti_noise::{Session, Speaker, Stage, Stop};
use audio_ninja::sink::overlay::{overlay, Overlay, OverlayEnd, FADE_MS, MOST};

const RATE: u32 = 8_000;
/// Both devices' buffers, and how often the session is asked.
const BUFFER: usize = 160;
const TICK: f64 = 0.005;

fn random(state: &mut u32) -> f64 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    f64::from(*state) / f64::from(u32::MAX) * 2.0 - 1.0
}

/// The way from a speaker to the microphone: when each echo arrives, and how
/// loud. They are 60 dB down after half a second.
fn path(metres: f64, gain: f64, seed: u32) -> Vec<(f64, f64)> {
    let mut state = seed;
    let first = metres / 343.0;
    let echo = |i: usize| {
        let late = 0.004 + 0.3 * (i as f64 / 40.0).powi(2);
        let loud = 0.35 * 10f64.powf(-3.0 * late / 0.5) * random(&mut state);
        (first + late, gain * loud)
    };
    let echoes: Vec<_> = (0..40).map(echo).collect();
    [vec![(first, gain)], echoes].concat()
}

struct Room {
    now: f64,
    /// Hz and amplitude at the microphone.
    hum: Vec<(f64, f64)>,
    turns: Vec<f64>,
    hiss: f64,
    /// Another sound, by time.
    other: fn(f64) -> f64,
    paths: Vec<Vec<(f64, f64)>>,
    near: Arc<Overlay>,
    end: OverlayEnd,
    /// What the speakers have played, from sample `dropped` on.
    played: Vec<VecDeque<f32>>,
    dropped: usize,
    out_rate: f64,
    buffers: usize,
    /// How late the output is heard, and what it says.
    latency: f64,
    mic_rate: f64,
    mic_samples: usize,
    mic_on: bool,
    arriving: VecDeque<(f64, Vec<f32>)>,
    last_hum: VecDeque<(f64, f64)>,
    /// The highest sample that the microphone heard in the last tick.
    peak: f64,
    state: u32,
    session: Session,
}

impl Room {
    fn new(hum: &[(f64, f64)], paths: Vec<Vec<(f64, f64)>>) -> Self {
        let (near, end) = overlay(RATE, paths.len());
        let near = Arc::new(near);
        let speaker = |channel| Speaker {
            output: near.clone(),
            channel,
        };
        let speakers: Vec<Speaker> = (0..paths.len()).map(speaker).collect();
        Self {
            now: 1.0,
            hum: hum.to_vec(),
            turns: vec![0.0; hum.len()],
            hiss: 0.0005,
            other: |_| 0.0,
            played: vec![VecDeque::new(); paths.len()],
            paths,
            session: Session::new(&speakers, RATE, 1_000_000_000),
            near,
            end,
            dropped: 0,
            out_rate: f64::from(RATE) * (1.0 + 60e-6),
            buffers: 0,
            latency: 0.045,
            mic_rate: f64::from(RATE) * (1.0 - 40e-6),
            mic_samples: 0,
            mic_on: true,
            arriving: VecDeque::new(),
            last_hum: VecDeque::new(),
            peak: 0.0,
            state: 7,
        }
    }

    /// What the speakers add at the microphone.
    fn speakers_at(&self, at: f64) -> f64 {
        let mut sum = 0.0;
        for (path, played) in self.paths.iter().zip(&self.played) {
            for (late, gain) in path {
                let place = (at - late - 1.0 - self.latency) * self.out_rate - self.dropped as f64;
                if place >= 0.0 {
                    let i = place as usize;
                    let (a, b) = (played.get(i), played.get(i + 1));
                    let (a, b) = (a.copied().unwrap_or(0.0), b.copied().unwrap_or(0.0));
                    sum += gain * (f64::from(a) + f64::from(b - a) * place.fract());
                }
            }
        }
        sum
    }

    fn tick(&mut self) -> Option<Stop> {
        self.now += TICK * (1.0 + 0.3 * random(&mut self.state));
        while self.buffers as f64 * BUFFER as f64 / self.out_rate + 1.0 <= self.now {
            let begins = self.buffers as f64 * BUFFER as f64 / self.out_rate + 1.0;
            self.buffers += 1;
            let mut out = vec![0.0; BUFFER * self.played.len()];
            let said = begins + self.latency + 0.002 * random(&mut self.state);
            self.end.mix_into(&mut out, false, (said * 1e9) as i64);
            for (c, played) in self.played.iter_mut().enumerate() {
                played.extend(out.iter().skip(c).step_by(self.paths.len()));
                if played.len() > RATE as usize * 2 {
                    played.drain(..BUFFER);
                    self.dropped += if c == 0 { BUFFER } else { 0 };
                }
            }
        }
        self.peak = 0.0;
        while self.mic_on && (self.mic_samples + BUFFER) as f64 / self.mic_rate + 1.0 <= self.now {
            let mut heard = Vec::with_capacity(BUFFER);
            for _ in 0..BUFFER {
                let at = self.mic_samples as f64 / self.mic_rate + 1.0;
                self.mic_samples += 1;
                let mut x = self.speakers_at(at) + self.hiss * random(&mut self.state);
                for ((hz, loud), turns) in self.hum.iter().zip(&mut self.turns) {
                    *turns += hz / self.mic_rate;
                    x += loud * (TAU * *turns).sin();
                }
                self.peak = self.peak.max(x.abs());
                self.last_hum.push_back((at, x));
                heard.push((x + (self.other)(at - 1.0)) as f32);
            }
            while self.last_hum.len() > RATE as usize {
                self.last_hum.pop_front();
            }
            let late = self.now + 0.004 * (1.0 + random(&mut self.state));
            self.arriving.push_back((late, heard));
        }
        let mut heard = Vec::new();
        while self.arriving.front().is_some_and(|a| a.0 <= self.now) {
            heard.extend(self.arriving.pop_front().unwrap().1);
        }
        self.session.step(&heard, (self.now * 1e9) as i64)
    }

    /// Go on for `seconds`, or until it stops.
    fn run(&mut self, seconds: f64) -> Option<Stop> {
        let until = self.now + seconds;
        while self.now < until {
            if let Some(stop) = self.tick() {
                return Some(stop);
            }
        }
        None
    }

    /// Until it cancels; how long that took.
    fn until_it_cancels(&mut self) -> f64 {
        let began = self.now;
        while self.session.stage() != Stage::Cancelling {
            assert_eq!(self.tick(), None, "{:?}", self.session.tones());
            assert!(self.now < began + 60.0);
        }
        self.now - began
    }

    /// How loud a tone really was in the last second.
    fn tone(&self, hz: f64) -> f64 {
        let n = self.last_hum.len() as f64;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, (at, x)) in self.last_hum.iter().enumerate() {
            let weight = 1.0 - (TAU * (i as f64 + 0.5) / n).cos();
            re += weight * x * (TAU * hz * at).cos();
            im += weight * x * (TAU * hz * at).sin();
        }
        2.0 * re.hypot(im) / n
    }

    /// Go on for `seconds`, whether or not it has stopped. The loudest that
    /// the speakers play meanwhile.
    fn loudest(&mut self, seconds: f64) -> f32 {
        let until = self.now + seconds;
        let mut most = 0.0f32;
        while self.now < until {
            let buffers = self.buffers;
            self.tick();
            let new = (self.buffers - buffers) * BUFFER;
            let samples = self.played.iter().flat_map(|p| p.iter().rev().take(new));
            most = samples.fold(most, |most, x| most.max(x.abs()));
        }
        most
    }
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

fn two_speakers() -> Vec<Vec<(f64, f64)>> {
    vec![path(2.4, 0.5, 11), path(3.1, 0.3, 12)]
}

#[test]
fn a_steady_hum_gets_at_least_10_db_quieter() {
    for (i, hz) in [60.0, 73.4, 100.02, 119.9].into_iter().enumerate() {
        let paths = vec![path(2.4, 0.5, 21 + i as u32), path(3.1, 0.3, 31 + i as u32)];
        let mut room = Room::new(&[(hz, 0.01)], paths);
        let took = room.until_it_cancels();
        assert_eq!(room.run(10.0), None);
        let after_ten = db(room.tone(hz) / 0.01);
        assert_eq!(room.run(20.0), None);
        let after_thirty = db(room.tone(hz) / 0.01);
        println!("{hz} Hz: starts after {took:.1} s, {after_ten:.1} dB, then {after_thirty:.1} dB");
        assert!(after_ten < -10.0 && after_thirty < -15.0);
    }
}

#[test]
fn several_tones_that_wander_get_quieter() {
    let hums = [(59.9, 0.01), (119.8, 0.006), (179.7, 0.003)];
    let mut room = Room::new(&hums, two_speakers());
    room.until_it_cancels();
    // As the mains do, and their harmonics with them.
    for i in 0..400 {
        let off = 0.03 * (f64::from(i) / 40.0).sin();
        for (n, hum) in room.hum.iter_mut().enumerate() {
            hum.0 = hums[n].0 + off * (n + 1) as f64;
        }
        assert_eq!(room.run(0.1), None, "after {} s", i / 10);
    }
    for (hz, loud) in [(59.9, 0.01), (119.8, 0.006), (179.7, 0.003)] {
        let quieter = db(room.tone(hz) / loud);
        println!("{hz} Hz: {quieter:.1} dB");
        assert!(quieter < -10.0, "{hz} Hz: {quieter}");
    }
}

#[test]
fn it_stops_before_it_gets_loud_when_it_makes_things_worse() {
    // The wires of the speakers are swapped, or something else is now in the
    // way: what made the hum quieter makes it louder.
    for change in [-1.0, 3.0] {
        let mut room = Room::new(&[(80.0, 0.01)], two_speakers());
        room.until_it_cancels();
        assert_eq!(room.run(8.0), None);
        for (_, gain) in room.paths.iter_mut().flatten() {
            *gain *= change;
        }
        let (mut most, changed) = (0.0f64, room.now);
        room.tick();
        let stop = loop {
            let stop = room.tick();
            most = most.max(room.peak);
            if stop.is_some() {
                break stop;
            }
        };
        let took = room.now - changed;
        println!(
            "times {change}: {stop:?} after {took:.2} s, {:.1} dB louder at most",
            db(most / 0.01)
        );
        // Right after the change, the anti-noise adds to the hum: 6 dB.
        assert!(most < 0.022 && took < 0.5, "{most} after {took} s");
        // The fade, and the buffer that it may begin in.
        room.loudest(0.1);
        assert_eq!(room.loudest(1.0), 0.0);
        const { assert!(FADE_MS < 100) };
    }
}

#[test]
fn it_plays_nothing_where_nothing_hums() {
    let mut room = Room::new(&[], two_speakers());
    room.hiss = 0.01;
    // Somebody talks, or plays the cello.
    room.other = |t| {
        let word = (t * 2.1).sin().max(0.0);
        0.02 * word * (TAU * 110.0 * t + 9.0 * (t * 3.0).sin()).sin()
    };
    assert_eq!(room.loudest(20.0), 0.0);
    assert_eq!(room.session.stage(), Stage::Listening);
}

#[test]
fn it_ends_by_itself() {
    let cancelling = || {
        let mut room = Room::new(&[(80.0, 0.01)], two_speakers());
        room.until_it_cancels();
        assert_eq!(room.run(6.0), None);
        room
    };
    // The microphone is unplugged.
    let mut room = cancelling();
    room.mic_on = false;
    let before = room.now;
    assert_eq!(room.run(1.0), Some(Stop::NoMicrophone));
    assert!(room.now - before < 0.3);

    // The fridge has done its work.
    let mut room = cancelling();
    room.hum[0].1 = 0.0;
    assert_eq!(room.run(20.0), Some(Stop::Gone));

    // The hum gets twice as loud, or somebody talks.
    let mut room = cancelling();
    room.hum[0].1 = 0.025;
    assert!(room.run(3.0).is_some());
    let mut room = cancelling();
    room.other = |t| 0.04 * (TAU * 140.0 * t).sin();
    assert_eq!(room.run(1.0), Some(Stop::Louder));

    // The output is taken for something else.
    let mut room = cancelling();
    room.near.close();
    assert_eq!(room.run(1.0), Some(Stop::PathChanged));
    room.loudest(0.1);
    assert_eq!(room.loudest(0.5), 0.0);
}

#[test]
fn it_never_plays_louder_than_it_may() {
    // The hum is so loud that these speakers can't keep up.
    let mut room = Room::new(&[(50.0, 0.3)], vec![path(3.0, 0.2, 5)]);
    assert_eq!(room.run(60.0), Some(Stop::TooWeak));
    assert!(room.loudest(0.1) <= MOST);

    // The microphone is in another room, and hears only its own fridge.
    let mut room = Room::new(&[(50.0, 0.01)], vec![path(3.0, 0.001, 5)]);
    assert_eq!(room.run(60.0), Some(Stop::TooWeak));

    // Anti-noise of at most 3 dB more than the hum, whatever it is for.
    let mut room = Room::new(&[(70.0, 0.01)], two_speakers());
    room.until_it_cancels();
    let mut most = 0.0f64;
    for i in 0..2000 {
        if i == 800 {
            room.hum[0].1 = 0.012;
        }
        room.tick();
        most = most.max(room.speakers_at(room.now - 0.05).abs());
    }
    assert!(most <= 0.0142, "{most}");
}
