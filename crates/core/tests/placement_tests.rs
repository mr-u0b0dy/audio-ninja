// SPDX-License-Identifier: Apache-2.0

//! Finding speakers in calculated rooms, from recordings to positions: walls
//! that echo, noise, a clock that runs fast, latencies nobody knows, a warm
//! room, and a microphone that isn't quite where it was asked to be.

use audio_ninja::calibration::{analyze_sequence, convolve, SweepSequence};
use audio_ninja::placement::{directions, distances, Expected, Listening};

const SR: u32 = 48_000;
/// At 25 °C. The solver takes it for 20 °C.
const C: f64 = 346.1;

type Point = [f64; 3];

struct Speaker {
    id: &'static str,
    /// From the seat's ear height: azimuth, elevation, distance.
    stands: (f64, f64, f64),
    /// What the layout says.
    layout: (f64, f64),
    /// How much of its sound comes straight; something may stand in the way.
    direct: f64,
}

const fn speaker(
    id: &'static str,
    stands: (f64, f64, f64),
    layout: (f64, f64),
    direct: f64,
) -> Speaker {
    Speaker {
        id,
        stands,
        layout,
        direct,
    }
}

struct Room {
    size: Point,
    /// Where the listener's ears are, from a corner on the floor.
    seat: Point,
    /// What a wall gives back.
    echo: f64,
    speakers: Vec<Speaker>,
}

/// Numbers between −1 and 1, the same every time.
struct Shaky(u64);

impl Shaky {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f64 / (1u64 << 30) as f64 - 1.0
    }
}

impl Room {
    fn position(&self, s: &Speaker) -> Point {
        let (az, el, d) = (s.stands.0.to_radians(), s.stands.1.to_radians(), s.stands.2);
        [
            self.seat[0] + d * az.sin() * el.cos(),
            self.seat[1] + d * az.cos() * el.cos(),
            self.seat[2] + d * el.sin(),
        ]
    }

    /// The response from a speaker to a microphone at `mic`, `late` samples
    /// later: its sound, and its echoes off up to two walls.
    fn response(&self, s: &Speaker, mic: Point, late: f64) -> Vec<f32> {
        let from = self.position(s);
        assert!(
            (0..3).all(|i| from[i] > 0.0 && from[i] < self.size[i]),
            "{} stands outside the room",
            s.id
        );
        // Along one side: the speaker, or its image behind either wall.
        let images = |i: usize| {
            let (x, wall) = (from[i], self.size[i]);
            [(x, 0), (-x, 1), (2.0 * wall - x, 1), (x + 2.0 * wall, 2)]
        };
        let mut ir = vec![0.0f32; SR as usize / 4];
        for (x, a) in images(0) {
            for (y, b) in images(1) {
                for (z, c) in images(2) {
                    let bounces = a + b + c;
                    if bounces > 2 {
                        continue;
                    }
                    let r =
                        ((x - mic[0]).powi(2) + (y - mic[1]).powi(2) + (z - mic[2]).powi(2)).sqrt();
                    let share = if bounces == 0 {
                        s.direct
                    } else {
                        self.echo.powi(bounces)
                    };
                    add_impulse(&mut ir, late + r / C * SR as f64, share / r);
                }
            }
        }
        ir
    }

    /// Record a run with the microphone `at` metres right and in front of
    /// the seat, up to 2 cm off each way, and hear when each speaker arrives.
    /// The seat itself is wherever the microphone was.
    fn listen(&self, at: (f64, f64), shaky: &mut Shaky) -> Vec<f64> {
        let mut mic = self.seat;
        if at != (0.0, 0.0) {
            mic[0] += at.0 + 0.02 * shaky.next();
            mic[1] += at.1 + 0.02 * shaky.next();
            mic[2] += 0.02 * shaky.next();
        }
        let latency = (0.2 + 0.1 * shaky.next()) * SR as f64;
        let drift = 60e-6 * shaky.next();

        let speakers = self.speakers.iter();
        let seq = SweepSequence::new(
            speakers.map(|s| (s.id.to_string(), false)).collect(),
            1.0,
            0.5,
            SR,
        )
        .repeated(2, 0.5);
        let signal = seq.signal(-12.0);
        let mut rec = vec![0.0f32; seq.total_frames as usize + SR as usize];
        for (step, &start) in seq.starts.iter().enumerate() {
            let late = latency + (start as f64 + latency) * drift;
            let whole = late.floor();
            let speaker = &self.speakers[seq.step_speaker(step)];
            let ir = self.response(speaker, mic, late - whole);
            let heard = convolve(&signal, &ir);
            for (r, h) in rec[start as usize + whole as usize..].iter_mut().zip(heard) {
                *r += h;
            }
        }
        for x in &mut rec {
            *x += 1e-4 * shaky.next() as f32;
        }
        let heard = analyze_sequence(&rec, &seq).unwrap();
        let all = heard.measurements.iter();
        all.map(|m| m.analysis.direct_s).collect()
    }

    /// The worst errors, in metres and degrees.
    fn errors(&self, seed: u64) -> (f64, f64) {
        let mut shaky = Shaky(seed);
        let seat = self.listen((0.0, 0.0), &mut shaky);
        let others = [(0.5, 0.0), (0.0, 0.5)].map(|at| Listening {
            at,
            arrivals_s: self.listen(at, &mut shaky),
        });

        // The first speaker's distance, by a tape that is 1 cm off.
        let found = distances(&seat, 0, self.speakers[0].stands.2 + 0.01);
        let found: Vec<f64> = found.into_iter().map(Option::unwrap).collect();
        let far = self
            .speakers
            .iter()
            .zip(&found)
            .map(|(s, d)| (d - s.stands.2).abs())
            .fold(0.0, f64::max);

        let layout: Vec<Expected> = self
            .speakers
            .iter()
            .map(|s| Expected {
                azimuth_deg: s.layout.0,
                elevation_deg: s.layout.1,
            })
            .collect();
        let mut off = 0.0f64;
        for known in [None, Some(&found[..])] {
            let to = directions(&layout, &seat, &others, known).unwrap();
            for (s, d) in self.speakers.iter().zip(&to.speakers) {
                let d = d.unwrap_or_else(|| panic!("no direction for {}: {to:?}", s.id));
                let turn = (d.azimuth_deg - s.stands.0 + 180.0).rem_euclid(360.0) - 180.0;
                off = off.max(turn.abs());
            }
        }
        (far, off)
    }

    fn check(&self) {
        let (far, off) = self.errors(1);
        assert!(far < 0.05, "a distance is {:.1} cm off", far * 100.0);
        assert!(off < 10.0, "a direction is {off:.1}° off");
    }
}

/// A band-limited impulse of `gain` at a fractional `at` (samples).
fn add_impulse(ir: &mut [f32], at: f64, gain: f64) {
    let centre = at.floor() as isize;
    for i in centre - 32..=centre + 32 {
        let Some(sample) = usize::try_from(i).ok().and_then(|i| ir.get_mut(i)) else {
            continue;
        };
        let x = i as f64 - at;
        let sinc = if x.abs() < 1e-12 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        };
        let window = 0.5 * (1.0 + (std::f64::consts::PI * x / 33.0).cos());
        *sample += (sinc * window * gain) as f32;
    }
}

#[test]
fn test_finds_a_surround_set_in_a_living_room() {
    Room {
        size: [4.6, 5.8, 2.5],
        seat: [2.1, 2.4, 1.1],
        echo: 0.7,
        speakers: vec![
            speaker("FL", (-36.0, 0.0, 2.7), (-30.0, 0.0), 1.0),
            speaker("FR", (31.0, 0.0, 2.9), (30.0, 0.0), 1.0),
            speaker("C", (2.0, -8.0, 2.5), (0.0, 0.0), 1.0),
            speaker("SL", (-104.0, 15.0, 1.7), (-110.0, 0.0), 1.0),
            speaker("SR", (125.0, 0.0, 1.9), (110.0, 0.0), 1.0),
        ],
    }
    .check();
}

#[test]
fn test_finds_a_stereo_pair() {
    Room {
        size: [3.4, 4.2, 2.6],
        seat: [1.8, 1.4, 1.2],
        echo: 0.6,
        speakers: vec![
            speaker("FL", (-25.0, 0.0, 2.1), (-30.0, 0.0), 1.0),
            speaker("FR", (37.0, 0.0, 1.9), (30.0, 0.0), 1.0),
        ],
    }
    .check();
}

#[test]
fn test_finds_speakers_overhead_and_one_behind_a_plant() {
    Room {
        size: [5.2, 6.4, 2.7],
        seat: [2.5, 2.9, 1.1],
        echo: 0.75,
        speakers: vec![
            speaker("FL", (-33.0, 0.0, 2.8), (-30.0, 0.0), 1.0),
            speaker("FR", (28.0, 0.0, 3.0), (30.0, 0.0), 1.0),
            // Its echoes are louder than itself.
            speaker("SL", (-97.0, 0.0, 2.0), (-90.0, 0.0), 0.5),
            speaker("SR", (88.0, 0.0, 2.2), (90.0, 0.0), 1.0),
            speaker("TFL", (-48.0, 38.0, 2.3), (-45.0, 35.0), 1.0),
            speaker("TFR", (52.0, 36.0, 2.3), (45.0, 35.0), 1.0),
        ],
    }
    .check();
}
