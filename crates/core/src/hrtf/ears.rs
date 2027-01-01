// SPDX-License-Identifier: Apache-2.0

//! Measured ears: how a head, and the ears on it, change a sound on its way
//! to each ear, for many directions.
//!
//! [`Ears::from_sofa`] makes them from measured impulse responses. Of each
//! response it keeps how loud every frequency arrives, and how much later the
//! sound reaches one ear than the other. What the measurement adds by itself
//! goes: the loudspeaker, the microphone and the part that is the same from
//! everywhere, which headphones have in them already (diffuse-field
//! equalization). Echoes of the room it was measured in go as well.
//!
//! [`Ears::towards`] gives the same for a direction between the measured
//! ones, and [`Response::impulses`] turns that into a filter for each ear at
//! any sample rate: minimum phase, and the delay. (Kistler and Wightman,
//! 1992: a delay and minimum phase are what a listener needs of an HRTF.)

use std::sync::{Arc, LazyLock};

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

use super::sofa::{towards, Sofa, SofaError};
use super::vector::{cross, dot, length, scaled, unit, Vector};

/// Distance of the frequencies that are kept, in Hz: as fine as 5.3 ms of a
/// response tell them apart.
const STEP_HZ: f32 = 187.5;
/// Frequencies that are kept, from 0 to 24 kHz.
const BINS: usize = 129;
/// Most directions that are kept: one about every 4°. What is between is
/// worked out.
const MAX_DIRECTIONS: usize = 2500;
/// Fewer can't say how it sounds from everywhere.
const MIN_DIRECTIONS: usize = 8;
/// Loudness is kept in this range around the average, in dB.
const RANGE_DB: std::ops::RangeInclusive<f32> = -40.0..=20.0;
/// Measurements say little about lower notes, and a head does nothing to
/// them: they pass as they are below the first, and as measured above the
/// second of these, in Hz.
const LOW_HZ: (f32, f32) = (150.0, 350.0);
/// What is kept of a response around its start, in seconds.
const BEFORE: f32 = 0.001;
const LENGTH: f32 = 1.0 / STEP_HZ;
/// The most one ear can be later than the other, in µs: a large head.
const MAX_ITD_US: f32 = 1_000.0;
/// How long a sound takes to the middle of the head, in µs. Both ears are
/// around it, so neither hears the future.
pub(super) const CENTRE_US: f32 = MAX_ITD_US / 2.0;

/// What the ears are, for showing to a person.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct About {
    /// What the measurement calls itself; empty if it doesn't.
    pub name: String,
    /// The terms it came with, as it says itself.
    pub license: String,
    /// Directions that are used.
    pub directions: usize,
    /// The lowest and the highest of them, in degrees.
    pub lowest: f32,
    pub highest: f32,
}

/// Measured ears.
#[derive(Clone)]
pub struct Ears {
    about: About,
    directions: Vec<Direction>,
}

impl std::fmt::Debug for Ears {
    /// Without the hundreds of thousands of levels.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Ears").field(&self.about).finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Direction {
    /// Front, left, up; 1 long.
    at: Vector,
    /// How much later the right ear hears it than the left, in µs.
    itd_us: f32,
    /// Level at the left and the right ear, in 1/100 dB.
    level: [[i16; BINS]; 2],
}

/// What both ears hear from one direction.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// How much later the right ear hears it than the left, in µs.
    pub itd_us: f32,
    /// Level in dB at the left and the right ear, each 187.5 Hz from 0.
    pub level_db: [Vec<f32>; 2],
}

impl Ears {
    /// The ears that come with Audio Ninja: a KEMAR dummy head with its
    /// normal ears, measured by Bill Gardner and Keith Martin at the MIT Media
    /// Laboratory in 1994.
    pub fn standard() -> Arc<Self> {
        static EARS: LazyLock<Arc<Ears>> = LazyLock::new(|| {
            let ears = Ears::from_bytes(include_bytes!("ears/kemar.ears"));
            Arc::new(ears.unwrap_or_else(|| unreachable!("a test reads this file")))
        });
        EARS.clone()
    }

    pub fn about(&self) -> &About {
        &self.about
    }

    /// The same ears with another name and terms.
    pub fn named(mut self, name: &str, license: &str) -> Self {
        self.about.name = name.into();
        self.about.license = license.into();
        self
    }

    /// Make ears of a SOFA file. Takes seconds for a large one.
    pub fn from_sofa(file: &[u8]) -> Result<Self, SofaError> {
        let sofa = Sofa::read(file)?;
        let chosen = choose(&sofa.sources);
        let mut lab = Lab::new(sofa.sample_rate);
        let mut measured: Vec<Measured> = Vec::with_capacity(chosen.len());
        for i in chosen {
            let Some(at) = unit(sofa.sources[i]) else {
                continue;
            };
            let ears = [0, 1].map(|ear| {
                let (samples, delay) = sofa.response(i, ear);
                lab.listen(samples, delay)
            });
            // A silent response is a hole in the measurement.
            if let [Some(left), Some(right)] = ears {
                measured.push(Measured {
                    at,
                    itd_us: (right.0 - left.0) * 1e6,
                    power: [left.1, right.1],
                });
            }
        }
        let about = About {
            name: sofa.name,
            license: sofa.license,
            ..About::default()
        };
        Self::from_measured(about, measured)
    }

    fn from_measured(mut about: About, mut measured: Vec<Measured>) -> Result<Self, SofaError> {
        if measured.len() < MIN_DIRECTIONS {
            return Err(SofaError::Unusable("it has too few directions"));
        }
        // A sound from the left reaches the left ear first. In a file where
        // it is the other way around, left and right are mixed up somewhere.
        let (mut same, mut all) = (0.0f32, 0.0f32);
        for m in &measured {
            same += m.itd_us * m.at[1];
            all += m.at[1].abs() * 400.0;
        }
        if !same.is_finite() || same.abs() < 0.3 * all || all == 0.0 {
            return Err(SofaError::Unusable(
                "the two ears don't hear sounds from the side at different times",
            ));
        }
        if same < 0.0 {
            for m in &mut measured {
                m.itd_us = -m.itd_us;
                m.power.swap(0, 1);
            }
        }

        let average = average(&measured);
        let directions: Vec<Direction> = measured
            .into_iter()
            .map(|m| Direction {
                at: m.at,
                itd_us: m.itd_us.clamp(-MAX_ITD_US, MAX_ITD_US),
                level: m.power.map(|power| {
                    std::array::from_fn(|k| {
                        let db = 10.0 * (power[k] / average[k]).max(1e-9).log10();
                        let db = db.clamp(*RANGE_DB.start(), *RANGE_DB.end());
                        (100.0 * db * measured_share(k as f32 * STEP_HZ)).round() as i16
                    })
                }),
            })
            .collect();
        let heights = directions.iter().map(|d| elevation(d.at));
        about.directions = directions.len();
        about.lowest = heights.clone().fold(90.0, f32::min).round();
        about.highest = heights.fold(-90.0, f32::max).round();
        Ok(Self { about, directions })
    }

    /// What both ears hear of a sound `azimuth` degrees to the left and
    /// `elevation` up: measured, or worked out from the directions around it.
    pub fn towards(&self, azimuth: f32, elevation: f32) -> Response {
        let mut level_db = [vec![0.0; BINS], vec![0.0; BINS]];
        let mut itd_us = 0.0;
        for (i, share) in self.around(towards(azimuth, elevation)) {
            let d = &self.directions[i];
            itd_us += share * d.itd_us;
            for (out, level) in level_db.iter_mut().zip(&d.level) {
                for (o, l) in out.iter_mut().zip(level) {
                    *o += share * f32::from(*l) / 100.0;
                }
            }
        }
        Response { itd_us, level_db }
    }

    /// The measured directions that make up `to`, and the share of each. The
    /// shares add up to 1.
    ///
    /// Three directions around it, if there are: of all that are, those with
    /// the smallest circle around them, as in a Delaunay triangulation.
    /// Otherwise two with it between them (all at ear height, say), or the
    /// nearest one (below the lowest).
    fn around(&self, to: Vector) -> Vec<(usize, f32)> {
        const NEAR: usize = 14;
        let mut near: Vec<(f32, usize)> = self
            .directions
            .iter()
            .enumerate()
            .map(|(i, d)| (dot(d.at, to), i))
            .collect();
        let by_distance = |a: &(f32, usize), b: &(f32, usize)| b.0.total_cmp(&a.0);
        if near.len() > NEAR {
            near.select_nth_unstable_by(NEAR, by_distance);
            near.truncate(NEAR);
        }
        near.sort_by(by_distance);
        let Some(&(closest, nearest)) = near.first() else {
            return Vec::new();
        };
        if closest > 0.999_999 {
            return vec![(nearest, 1.0)];
        }
        let at = |n: usize| self.directions[near[n].1].at;

        let mut best: Option<(f32, Vec<(usize, f32)>)> = None;
        for a in 0..near.len() {
            for b in a + 1..near.len() {
                for c in b + 1..near.len() {
                    let Some((circle, shares)) = triangle([at(a), at(b), at(c)], to) else {
                        continue;
                    };
                    if best.as_ref().is_none_or(|(least, _)| circle < *least) {
                        let of = [a, b, c].map(|n| near[n].1);
                        best = Some((circle, of.into_iter().zip(shares).collect()));
                    }
                }
            }
        }
        if let Some((_, shares)) = best {
            return shares;
        }

        let mut best: Option<(f32, Vec<(usize, f32)>)> = None;
        for a in 0..near.len() {
            for b in a + 1..near.len() {
                let Some((gap, share)) = between(at(a), at(b), to) else {
                    continue;
                };
                if best.as_ref().is_none_or(|(least, _)| gap < *least) {
                    best = Some((gap, vec![(near[a].1, 1.0 - share), (near[b].1, share)]));
                }
            }
        }
        best.map_or_else(|| vec![(nearest, 1.0)], |(_, shares)| shares)
    }

    /// As a file of Audio Ninja's own, a few hundred kB.
    pub fn to_bytes(&self) -> Vec<u8> {
        let about = serde_json::to_vec(&self.about).unwrap_or_default();
        let mut out = MAGIC.to_vec();
        out.extend((about.len() as u32).to_le_bytes());
        out.extend(&about);
        for d in &self.directions {
            for v in d.at.iter().chain([&d.itd_us]) {
                out.extend(v.to_le_bytes());
            }
            for l in d.level.iter().flatten() {
                out.extend(l.to_le_bytes());
            }
        }
        out
    }

    /// Read what [`Self::to_bytes`] wrote; `None` if it is anything else.
    pub fn from_bytes(file: &[u8]) -> Option<Self> {
        let rest = file.strip_prefix(MAGIC)?;
        let (bytes, rest) = rest.split_first_chunk::<4>()?;
        let (about, rest) = rest.split_at_checked(u32::from_le_bytes(*bytes) as usize)?;
        let about: About = serde_json::from_slice(about).ok()?;
        const EACH: usize = 4 * 4 + 2 * 2 * BINS;
        let (records, over) = rest.as_chunks::<EACH>();
        let n = records.len();
        if !over.is_empty()
            || n != about.directions
            || !(MIN_DIRECTIONS..=MAX_DIRECTIONS).contains(&n)
        {
            return None;
        }
        let directions = records.iter().map(|r| {
            let (floats, levels) = r.split_at(16);
            let f: [f32; 4] = std::array::from_fn(|i| {
                f32::from_le_bytes(std::array::from_fn(|b| floats[4 * i + b]))
            });
            let level = |ear: usize| {
                std::array::from_fn(|k| {
                    let at = 2 * (ear * BINS + k);
                    i16::from_le_bytes([levels[at], levels[at + 1]])
                })
            };
            let d = Direction {
                at: [f[0], f[1], f[2]],
                itd_us: f[3],
                level: [level(0), level(1)],
            };
            let loud = (100.0 * RANGE_DB.start()) as i16..=(100.0 * RANGE_DB.end()) as i16;
            let fine = (length(d.at) - 1.0).abs() < 1e-3
                && d.itd_us.abs() <= MAX_ITD_US
                && d.level.iter().flatten().all(|l| loud.contains(l));
            fine.then_some(d)
        });
        Some(Self {
            about,
            directions: directions.collect::<Option<_>>()?,
        })
    }
}

const MAGIC: &[u8] = b"ANEARS1\n";

/// How much of what was measured counts at `hz`.
fn measured_share(hz: f32) -> f32 {
    let (from, to) = LOW_HZ;
    let t = ((hz.max(1.0) / from).ln() / (to / from).ln()).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn elevation(at: Vector) -> f32 {
    at[2].clamp(-1.0, 1.0).asin().to_degrees()
}

/// The shares of three directions that `to` is between, and how large the
/// circle around the three is.
fn triangle(of: [Vector; 3], to: Vector) -> Option<(f32, [f32; 3])> {
    let [a, b, c] = of;
    let volume = dot(a, cross(b, c));
    if volume.abs() < 1e-6 {
        return None; // on one line, seen from the head
    }
    let shares = [
        dot(to, cross(b, c)),
        dot(a, cross(to, c)),
        dot(a, cross(b, to)),
    ]
    .map(|v| v / volume);
    if shares.iter().any(|s| *s < -1e-4) {
        return None;
    }
    let sides = [(a, b), (b, c), (c, a)].map(|(p, q)| length(super::vector::sub(p, q)));
    let flat = cross(super::vector::sub(b, a), super::vector::sub(c, a));
    let radius = sides.iter().product::<f32>() / (2.0 * length(flat)).max(1e-12);
    let sum: f32 = shares.iter().map(|s| s.max(0.0)).sum();
    Some((radius, shares.map(|s| s.max(0.0) / sum)))
}

/// Where `to` is on the way from `a` to `b`, from 0 to 1, if it is beside
/// that way, and how long the way is.
fn between(a: Vector, b: Vector, to: Vector) -> Option<(f32, f32)> {
    let across = unit(cross(a, b))?;
    let over = dot(to, across);
    let on = unit(super::vector::sub(to, scaled(across, over)))?;
    let angle = |p: Vector, q: Vector| dot(p, q).clamp(-1.0, 1.0).acos();
    let way = angle(a, b);
    let (from, rest) = (angle(a, on), angle(on, b));
    (from + rest < way + 1e-3).then(|| (way, (from / way).clamp(0.0, 1.0)))
}

/// Which measurements to use: those from one distance, each direction once,
/// and not more than are heard apart.
fn choose(sources: &[Vector]) -> Vec<usize> {
    // The distance with the most directions; of equals, the farthest, because
    // speakers are rarely nearer than a metre.
    let mut distances: Vec<f32> = sources.iter().map(|s| length(*s)).collect();
    distances.sort_by(f32::total_cmp);
    let mut shell = (0.0, f32::MAX, 0);
    let mut from = 0;
    for i in 1..=distances.len() {
        if i == distances.len() || distances[i] > 1.1 * distances[from] {
            if i - from >= shell.2 {
                shell = (distances[from], distances[i - 1], i - from);
            }
            from = i;
        }
    }
    let inside = |i: &usize| (shell.0..=shell.1).contains(&length(sources[*i]));
    let mut of: Vec<(usize, Vector)> = (0..sources.len())
        .filter(inside)
        .filter_map(|i| unit(sources[i]).map(|d| (i, d)))
        .collect();
    // From ear height outwards, so that most is left where most speakers are.
    of.sort_by(|a, b| a.1[2].abs().total_cmp(&b.1[2].abs()));
    let mut apart = 0.2f32.to_radians();
    loop {
        let least = apart.cos();
        let mut kept: Vec<(usize, Vector)> = Vec::new();
        for (i, d) in &of {
            if kept.iter().rev().all(|(_, k)| dot(*k, *d) < least) {
                kept.push((*i, *d));
                if kept.len() > MAX_DIRECTIONS {
                    break;
                }
            }
        }
        if kept.len() <= MAX_DIRECTIONS {
            return kept.into_iter().map(|(i, _)| i).collect();
        }
        apart = (apart * 1.25).max(1.5f32.to_radians());
    }
}

/// One measured direction.
struct Measured {
    at: Vector,
    itd_us: f32,
    /// How much arrives of each frequency.
    power: [Vec<f32>; 2],
}

/// What arrives of each frequency on average over all directions and both
/// ears: everything that isn't about where a sound comes from.
fn average(measured: &[Measured]) -> Vec<f32> {
    // Each direction counts for the part of the sphere that is nearest to it,
    // found with points that are spread evenly. Parts that weren't measured,
    // below the lowest direction mostly, don't count.
    const POINTS: usize = 2000;
    let turn = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    let far = 15f32.to_radians().cos();
    let mut counts = vec![0u32; measured.len()];
    for p in 0..POINTS {
        let z = 1.0 - (2 * p + 1) as f32 / POINTS as f32;
        let (sin, cos) = (turn * p as f32).sin_cos();
        let r = (1.0 - z * z).sqrt();
        let point = [r * cos, r * sin, z];
        let near = measured
            .iter()
            .enumerate()
            .map(|(i, m)| (dot(m.at, point), i))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = near.filter(|(d, _)| *d > far) {
            counts[i] += 1;
        }
    }
    let mut average = vec![0.0f32; BINS];
    for (m, n) in measured.iter().zip(&counts) {
        for power in &m.power {
            for (a, p) in average.iter_mut().zip(power) {
                *a += *n as f32 * p;
            }
        }
    }
    let n = 2.0 * counts.iter().sum::<u32>().max(1) as f32;
    average.iter().map(|a| (a / n).max(1e-20)).collect()
}

/// Takes measured responses apart.
struct Lab {
    rate: f32,
    forward: Arc<dyn Fft<f32>>,
    back: Arc<dyn Fft<f32>>,
}

impl Lab {
    fn new(rate: f32) -> Self {
        let n = (4.0 * LENGTH * rate) as usize;
        let n = n.next_power_of_two();
        let mut planner = FftPlanner::new();
        Self {
            rate,
            forward: planner.plan_fft_forward(n),
            back: planner.plan_fft_inverse(n),
        }
    }

    /// When the sound arrives in `samples`, in seconds, and how much of each
    /// frequency. `None` if nothing does.
    fn listen(&mut self, samples: &[f32], delay: f32) -> Option<(f32, Vec<f32>)> {
        let n = self.forward.len();
        let rate = self.rate;
        let peak = samples.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        if peak < 1e-12 {
            return None;
        }
        let start = samples.iter().position(|x| x.abs() >= 0.1 * peak)?;
        let before = (BEFORE * rate) as usize;
        let from = start.saturating_sub(before);
        let length = (LENGTH * rate) as usize;
        let part = &samples[from..samples.len().min(from + length)];
        // In quickly, and out over the last quarter.
        let (fade_in, fade_out) = (before.min(start) / 4, length / 4);
        let mut spectrum = vec![Complex32::default(); n];
        for (i, (s, x)) in spectrum.iter_mut().zip(part).enumerate() {
            let ramp = |i: usize, over: usize| {
                let t = ((i as f32 + 0.5) / over.max(1) as f32).min(1.0);
                0.5 - 0.5 * (std::f32::consts::PI * t).cos()
            };
            s.re = x / peak * ramp(i, fade_in) * ramp(length - 1 - i, fade_out);
        }
        self.forward.process(&mut spectrum);

        // The rest of the delay is where the response fits best on the one
        // with the same levels and no delay at all. What a person goes by is
        // below 3 kHz.
        let log: Vec<f32> = spectrum.iter().map(|s| s.norm().max(1e-6).ln()).collect();
        let bare = minimum_phase(&log, &self.forward, &self.back);
        let hz = rate / n as f32;
        let mut fit: Vec<Complex32> = spectrum
            .iter()
            .zip(&bare)
            .map(|(a, b)| a * b.conj())
            .collect();
        for (k, f) in fit.iter_mut().enumerate() {
            let at = k.min(n - k) as f32 * hz;
            let heard = (200.0..3_000.0).contains(&at);
            *f = if heard {
                *f / f.norm().sqrt().max(1e-9)
            } else {
                Complex32::default()
            };
        }
        self.back.process(&mut fit);
        let (best, _) = fit
            .iter()
            .take(length)
            .enumerate()
            .max_by(|a, b| a.1.re.total_cmp(&b.1.re))?;
        let y = |i: usize| fit[(i + n) % n].re;
        let (a, b, c) = (y(best + n - 1), y(best), y(best + 1));
        let bend = a - 2.0 * b + c;
        let between = if bend < 0.0 {
            0.5 * (a - c) / bend
        } else {
            0.0
        };
        let arrives = (from as f32 + delay + best as f32 + between) / rate;

        // Above this the measurement has nothing, and what is there last holds.
        let top = (0.45 * rate).min(20_000.0);
        let power = (0..BINS)
            .map(|k| {
                let at = (k as f32 * STEP_HZ).min(top) / hz;
                let (i, share) = (at as usize, at.fract());
                let power = |i: usize| spectrum[i].norm_sqr() * peak * peak;
                power(i) * (1.0 - share) + power(i + 1) * share
            })
            .collect();
        Some((arrives, power))
    }
}

/// The spectrum with these levels (natural logarithm, one for each bin) and
/// the least delay there can be, made with the real cepstrum.
fn minimum_phase(
    log: &[f32],
    forward: &Arc<dyn Fft<f32>>,
    back: &Arc<dyn Fft<f32>>,
) -> Vec<Complex32> {
    let n = log.len();
    let mut c: Vec<Complex32> = log.iter().map(|l| Complex32::new(*l, 0.0)).collect();
    back.process(&mut c);
    for (i, v) in c.iter_mut().enumerate() {
        let fold = match i {
            0 => 1.0,
            _ if i == n / 2 => 1.0,
            _ if i < n / 2 => 2.0,
            _ => 0.0,
        };
        *v = Complex32::new(v.re * fold / n as f32, 0.0);
    }
    forward.process(&mut c);
    c.iter().map(|v| v.exp()).collect()
}

/// Samples on each side of the filter that delays by parts of a sample.
const SINC: usize = 12;

impl Response {
    /// The impulse responses to the left and the right ear at `rate`. Both
    /// are as long, and have `CENTRE_US` (and the samples that a part of one
    /// takes) before the middle of the head.
    pub fn impulses(&self, rate: u32, planner: &mut FftPlanner<f32>) -> [Vec<f32>; 2] {
        let rate = rate as f32;
        let length = (LENGTH * rate).ceil() as usize;
        let n = (8 * length).next_power_of_two();
        let (forward, back) = (planner.plan_fft_forward(n), planner.plan_fft_inverse(n));
        let half_itd = self.itd_us.clamp(-MAX_ITD_US, MAX_ITD_US) / 2.0;
        let latest = (1e-6 * MAX_ITD_US * rate).ceil() as usize;
        let hz = rate / n as f32;
        [0, 1].map(|ear| {
            let level = &self.level_db[ear];
            let log: Vec<f32> = (0..n)
                .map(|k| {
                    let at = k.min(n - k) as f32 * hz / STEP_HZ;
                    let (i, share) = (at as usize, at.fract());
                    let of = |i: usize| level.get(i).or(level.last()).copied().unwrap_or(0.0);
                    let db = of(i) * (1.0 - share) + of(i + 1) * share;
                    db * std::f32::consts::LN_10 / 20.0
                })
                .collect();
            let mut bare = minimum_phase(&log, &forward, &back);
            back.process(&mut bare);

            let side = if ear == 0 { -1.0 } else { 1.0 };
            let delay = (CENTRE_US + side * half_itd) * 1e-6 * rate;
            let (whole, part) = (delay as usize, delay.fract());
            let sinc: Vec<f32> = (0..=2 * SINC)
                .map(|i| {
                    let x = i as f32 - SINC as f32 - part;
                    let window = (std::f32::consts::FRAC_PI_2 * x / (SINC + 1) as f32).cos();
                    let px = std::f32::consts::PI * x;
                    let sinc = if px.abs() < 1e-4 { 1.0 } else { px.sin() / px };
                    sinc * window * window
                })
                .collect();
            let mut out = vec![0.0f32; length + latest + 2 * SINC + 1];
            let fade = length / 4;
            for (i, b) in bare.iter().take(length).enumerate() {
                let end = ((length - i) as f32 / fade as f32).min(1.0);
                let b = b.re / n as f32 * (0.5 - 0.5 * (std::f32::consts::PI * end).cos());
                for (o, s) in out[whole + i..].iter_mut().zip(&sinc) {
                    *o += b * s;
                }
            }
            out
        })
    }

    /// Samples from a sound at the middle of the head to what both ears get of
    /// it at `rate`.
    pub(super) fn centre(rate: u32) -> usize {
        (CENTRE_US * 1e-6 * rate as f32).round() as usize + SINC
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apart(a: &Response, b: &Response) -> (f32, f32) {
        let level = a.level_db.iter().flatten().zip(b.level_db.iter().flatten());
        // To 16 kHz: above that, a few mm of an ear change everything.
        let off: f32 = level.map(|(a, b)| (a - b).abs()).sum();
        (off / (2 * BINS) as f32, (a.itd_us - b.itd_us).abs())
    }

    /// Leave out a direction that was measured, work it out from the ones
    /// around it, and compare.
    #[test]
    fn test_between_directions_is_close_to_what_was_measured() {
        let all = Ears::standard();
        let (mut level, mut delay, mut nearest, mut n) = (0.0, 0.0, 0.0, 0.0);
        for i in (0..all.directions.len()).step_by(7) {
            let mut others = (*all).clone();
            let left_out = others.directions.swap_remove(i);
            let [x, y, z] = left_out.at;
            if elevation(left_out.at) < -35.0 {
                continue; // the lowest row has nothing below it
            }
            let (azimuth, up) = (y.atan2(x).to_degrees(), z.asin().to_degrees());
            let measured = all.towards(azimuth, up);
            let (off, late) = apart(&others.towards(azimuth, up), &measured);
            let near = others
                .directions
                .iter()
                .max_by(|a, b| dot(a.at, left_out.at).total_cmp(&dot(b.at, left_out.at)))
                .unwrap();
            let near = Ears {
                about: About::default(),
                directions: vec![near.clone()],
            };
            nearest += apart(&near.towards(azimuth, up), &measured).0;
            level += off;
            delay += late;
            n += 1.0;
            assert!(
                off < 5.0 && late < 60.0,
                "{azimuth}° {up}°: {off} dB {late} µs"
            );
        }
        let (level, delay, nearest) = (level / n, delay / n, nearest / n);
        assert!(level < 2.0 && delay < 12.0, "{level} dB, {delay} µs");
        assert!(
            level < 0.8 * nearest,
            "{level} dB, the nearest {nearest} dB"
        );
    }

    #[test]
    fn test_shares_around_a_direction() {
        let ears = Ears::standard();
        for i in 0..400 {
            let to = towards(i as f32 * 7.3, -60.0 + (i * 37 % 150) as f32);
            let shares = ears.around(to);
            let sum: f32 = shares.iter().map(|(_, s)| s).sum();
            assert!((sum - 1.0).abs() < 1e-4);
            assert!((1..=3).contains(&shares.len()) && shares.iter().all(|(_, s)| *s >= 0.0));
        }
        // A measured one is itself; below the lowest, the nearest two.
        assert_eq!(ears.around(ears.directions[100].at), [(100, 1.0)]);
        assert!(ears.around(towards(10.0, -80.0)).len() <= 2);
    }

    /// Ears that were only measured at ear height still go around.
    #[test]
    fn test_a_flat_ring_works() {
        let mut ring = (*Ears::standard()).clone();
        ring.directions.retain(|d| d.at[2].abs() < 0.01);
        let n = ring.directions.len();
        assert_eq!(n, 72);
        let between = ring.around(towards(32.5, 0.0));
        assert_eq!(between.len(), 2);
        assert!((between[0].1 - 0.5).abs() < 0.01);
        // A speaker above plays from below itself.
        assert!(ring.around(towards(32.5, 40.0)).len() <= 2);
    }

    #[test]
    fn test_directions_are_thinned_and_from_one_distance() {
        // 1° apart at one metre, and a few at half of it.
        let mut sources: Vec<Vector> = (0..360)
            .flat_map(|a| {
                (-60..=60)
                    .step_by(2)
                    .map(move |e| towards(a as f32, e as f32))
            })
            .collect();
        let far = sources.len();
        sources.extend((0..50).map(|a| scaled(towards(a as f32, 0.0), 0.5)));
        let kept = choose(&sources);
        assert!(kept.len() <= MAX_DIRECTIONS && kept.len() > MAX_DIRECTIONS / 2);
        assert!(kept.iter().all(|i| *i < far));
        // The same direction twice counts once.
        assert_eq!(choose(&[sources[0], sources[0], sources[5]]).len(), 2);
    }
}
