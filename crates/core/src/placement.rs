// SPDX-License-Identifier: Apache-2.0

//! Where speakers stand, from when their sound arrives at a microphone.
//!
//! **Distance.** One recording says how much later one speaker's sound
//! arrives than another's, but not how long any of it took: nobody knows how
//! long the output and the microphone take. So one distance has to be
//! measured with a tape. [`distances`] works out the others from it.
//!
//! **Direction.** With the microphone half a metre to the right, speakers on
//! the right are heard earlier and those on the left later. A second place,
//! half a metre in front, tells front from back. Each recording has an
//! unknown delay of its own, so only what the speakers do differently counts,
//! and a direction can't be had for one speaker alone. [`directions`] finds
//! the ones that fit all recordings best.
//!
//! All of this holds only for speakers whose delays differ by nothing but
//! their distance: those of one output. Heights aren't measured; they are
//! taken from the layout.
//!
//! x is to the right of the seat, y to the front and z up, in metres.

use std::f64::consts::{PI, TAU};

/// At 20 °C. A room 5 °C warmer or colder changes it by 1 %.
pub const SPEED_OF_SOUND_M_S: f64 = 343.0;

/// A speaker nearer than this, or farther than [`FARTHEST_M`], is taken for a
/// mistake.
pub const NEAREST_M: f64 = 0.2;
pub const FARTHEST_M: f64 = 30.0;

/// How well an arrival says how far the sound went, in metres.
const HEARD_M: f64 = 0.015;
/// How well somebody puts a microphone where they were asked to.
const PUT_M: f64 = 0.03;
/// How well the layout knows a speaker's height, in radians.
const HEIGHT_RAD: f64 = 10.0 * PI / 180.0;
/// A usual distance, for when none is known. It matters little.
const USUAL_M: (f64, f64) = (2.5, 1.0);
/// How well a distance is known that was measured with a tape.
const TAPE_M: f64 = 0.03;

/// A direction less certain than this is none.
pub const WORST_DEG: f64 = 12.0;
/// Two answers fit equally well when their squared errors differ by less.
const SAME_FIT: f64 = 9.0;
/// The layout decides for one of two answers when it is this much nearer to
/// it, in degrees.
const LAYOUT_DECIDES_DEG: f64 = 30.0;

/// The distances of speakers whose sound arrives at `arrivals_s`, when the
/// one at `known` is `known_m` away. `None` for a distance that can't be:
/// then that speaker has a delay of its own, or `known_m` is wrong.
pub fn distances(arrivals_s: &[f64], known: usize, known_m: f64) -> Vec<Option<f64>> {
    arrivals_s
        .iter()
        .map(|t| known_m + (t - arrivals_s[known]) * SPEED_OF_SOUND_M_S)
        .map(|d| (NEAREST_M..=FARTHEST_M).contains(&d).then_some(d))
        .collect()
}

/// A speaker as the layout has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expected {
    pub azimuth_deg: f64,
    pub elevation_deg: f64,
}

/// What a microphone heard away from the seat.
#[derive(Clone, Debug, PartialEq)]
pub struct Listening {
    /// Where it was: to the right of the seat and in front of it.
    pub at: (f64, f64),
    /// When each speaker arrived, in the speakers' order.
    pub arrivals_s: Vec<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Direction {
    pub azimuth_deg: f64,
    /// It is this far off, give or take.
    pub within_deg: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Directions {
    /// One per speaker. `None` for one that doesn't fit with the others, or
    /// whose direction can't be told well enough.
    pub speakers: Vec<Option<Direction>>,
    /// Two answers fit, such as in front and behind, and the layout decided.
    pub layout_decided: bool,
    /// There was more to go by than it takes, and it agrees.
    pub checked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoDirections {
    #[error("directions need at least two speakers on one output")]
    TooFewSpeakers,
    #[error("directions need the microphone at two more places, one to the side and one in front")]
    TooFewPlaces,
    #[error(
        "the measurements don't agree; put the microphone at each place again, and keep it still"
    )]
    Disagree,
    #[error("the microphone heard the same as at the seat. Was it moved?")]
    NotMoved,
    #[error("two answers fit equally well, and the layout is near neither")]
    Ambiguous,
    #[error(
        "left and right came out the wrong way round. Was the microphone to the right of the seat, \
         or are two speakers wired the wrong way round?"
    )]
    SidesSwapped,
    #[error(
        "front and back came out the wrong way round. Was the microphone in front of the seat?"
    )]
    FrontBehind,
}

/// The directions of speakers, from when they arrive at the seat (`seat_s`)
/// and at two or more `others` places.
///
/// `distances_m` are the measured distances; without them the answer is only
/// a little less certain.
pub fn directions(
    expected: &[Expected],
    seat_s: &[f64],
    others: &[Listening],
    distances_m: Option<&[f64]>,
) -> Result<Directions, NoDirections> {
    let n = expected.len();
    if n < 2 {
        return Err(NoDirections::TooFewSpeakers);
    }
    let room =
        Room::new(expected, seat_s, others, distances_m).ok_or(NoDirections::TooFewPlaces)?;

    if room.never_moved() {
        return Err(NoDirections::NotMoved);
    }

    // Leave out one speaker after another until the rest agree. With fewer
    // than five left, some answer fits too often.
    let mut used: Vec<usize> = (0..n).collect();
    let (best, layout_decided) = loop {
        let fits = room.fits(&used);
        let Some(best) = fits.first() else {
            return Err(NoDirections::Disagree);
        };
        if best.error <= usual_error(spare(used.len(), others.len()), used.len() < n) {
            break room.choose(&used, fits)?;
        }
        if used.len() < 6 {
            return Err(NoDirections::Disagree);
        }
        let without =
            |out: usize| -> Vec<usize> { used.iter().copied().filter(|&i| i != out).collect() };
        used = used
            .iter()
            .filter_map(|&out| {
                let rest = without(out);
                let error = room.fits(&rest).first()?.error;
                Some((rest, error))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or(NoDirections::Disagree)?
            .0;
    };

    // A step to the wrong side gives the mirror image, which fits as well.
    let off = |mirror: fn(f64) -> f64| room.off_layout(&used, &best, mirror);
    let straight = off(|az| az);
    if straight - off(|az| -az) > LAYOUT_DECIDES_DEG {
        return Err(NoDirections::SidesSwapped);
    }
    if straight - off(|az| 180.0 - az) > LAYOUT_DECIDES_DEG {
        return Err(NoDirections::FrontBehind);
    }

    let mut speakers = vec![None; n];
    for (&i, direction) in used.iter().zip(&best.directions) {
        speakers[i] = (direction.within_deg <= WORST_DEG).then_some(*direction);
    }
    Ok(Directions {
        speakers,
        layout_decided,
        checked: spare(used.len(), others.len()) > 0,
    })
}

/// How many more measurements there are than it takes: each place gives one
/// per speaker, less its own delay, and each speaker takes one.
fn spare(speakers: usize, places: usize) -> usize {
    (speakers * places).saturating_sub(speakers + places)
}

/// The most a sum of squared errors comes to, when nothing went wrong and
/// `spare` measurements could show it. With one speaker left out the rest
/// have to agree better: they were chosen because they do.
fn usual_error(spare: usize, some_left_out: bool) -> f64 {
    let (one, more) = if some_left_out {
        (3.0, 1.0)
    } else {
        (8.0, 3.0)
    };
    one + more * spare as f64
}

struct Room<'a> {
    expected: &'a [Expected],
    /// How much farther than at the seat each speaker is at each place, but
    /// for something that is the same for all speakers.
    farther_m: Vec<Vec<f64>>,
    at: Vec<(f64, f64)>,
    /// Each speaker's distance from the seat, but for `distance_error`.
    distance_m: Vec<f64>,
    distance_error: f64,
}

/// Directions that fit, and how well.
struct Fit {
    directions: Vec<Direction>,
    /// Sum of squared errors, each over what is usual.
    error: f64,
}

impl<'a> Room<'a> {
    /// `None` when the places are all in one line with the seat.
    fn new(
        expected: &'a [Expected],
        seat_s: &[f64],
        others: &[Listening],
        distances_m: Option<&[f64]>,
    ) -> Option<Self> {
        let n = expected.len();
        let at: Vec<_> = others.iter().map(|o| o.at).collect();
        // Places at right angles are best; 20° between them is too little.
        let apart = at.iter().enumerate().any(|(i, a)| {
            at[..i].iter().any(|b| {
                let cross = a.0 * b.1 - a.1 * b.0;
                cross.abs() > 0.34 * a.0.hypot(a.1) * b.0.hypot(b.1)
            })
        });
        if !apart {
            return None;
        }
        let farther_m = others
            .iter()
            .map(|o| {
                let later = o.arrivals_s.iter().zip(seat_s);
                let m: Vec<f64> = later.map(|(a, b)| (a - b) * SPEED_OF_SOUND_M_S).collect();
                let mean = m.iter().sum::<f64>() / n as f64;
                m.iter().map(|x| x - mean).collect()
            })
            .collect();
        let (distance_m, distance_error) = match distances_m {
            Some(d) => (d.to_vec(), TAPE_M),
            None => {
                let mean = seat_s.iter().sum::<f64>() / n as f64;
                let usual = |t: &f64| USUAL_M.0 + (t - mean) * SPEED_OF_SOUND_M_S;
                (seat_s.iter().map(usual).collect(), USUAL_M.1)
            }
        };
        Some(Self {
            expected,
            farther_m,
            at,
            distance_m,
            distance_error,
        })
    }

    /// At some place the speakers sound as they do at the seat, though the
    /// layout has them differ.
    fn never_moved(&self) -> bool {
        self.at.iter().zip(&self.farther_m).any(|(at, heard)| {
            let nearer = (0..self.expected.len()).map(|i| {
                let azimuth = self.expected[i].azimuth_deg.to_radians();
                self.level(i) * (at.0 * azimuth.sin() + at.1 * azimuth.cos())
            });
            let usual = spread(nearer);
            usual > 0.5 * at.0.hypot(at.1) && spread(heard.iter().copied()) < 0.15 * usual
        })
    }

    /// Every set of directions of the `used` speakers that fits better than
    /// those like it, the best first.
    fn fits(&self, used: &[usize]) -> Vec<Fit> {
        let mut fits: Vec<Fit> = Vec::new();
        for start in self.starts(used) {
            let Some(fit) = self.refine(used, start) else {
                continue;
            };
            let known = fits.iter().any(|f| {
                let pairs = f.directions.iter().zip(&fit.directions);
                pairs
                    .map(|(a, b)| turn_deg(a.azimuth_deg - b.azimuth_deg).abs())
                    .all(|d| d < 3.0)
            });
            if !known {
                fits.push(fit);
            }
        }
        fits.sort_by(|a, b| a.error.total_cmp(&b.error));
        fits
    }

    /// The best of `fits`, or, among several as good, the one the layout is
    /// near to.
    fn choose(&self, used: &[usize], mut fits: Vec<Fit>) -> Result<(Fit, bool), NoDirections> {
        let best = fits[0].error;
        fits.retain(|f| f.error < best + SAME_FIT);
        if fits.len() == 1 {
            return Ok((fits.remove(0), false));
        }
        let off = |f: &Fit| self.off_layout(used, f, |az| az);
        fits.sort_by(|a, b| off(a).total_cmp(&off(b)));
        if off(&fits[1]) - off(&fits[0]) < LAYOUT_DECIDES_DEG {
            return Err(NoDirections::Ambiguous);
        }
        Ok((fits.remove(0), true))
    }

    /// How far `fit`, seen in a `mirror`, is from the layout, in degrees.
    fn off_layout(&self, used: &[usize], fit: &Fit, mirror: fn(f64) -> f64) -> f64 {
        let squares = used
            .iter()
            .zip(&fit.directions)
            .map(|(&i, d)| turn_deg(mirror(d.azimuth_deg) - self.expected[i].azimuth_deg).powi(2));
        (squares.sum::<f64>() / used.len() as f64).sqrt()
    }

    /// Rough azimuths (radians) to start from. From far away, moving the
    /// microphone makes a speaker nearer by the part of the step that points
    /// to it. So the steps give each speaker's direction as a point on a
    /// circle around a centre that is the same for all, and unknown. That
    /// centre is on a circle around the first speaker's point: go round it.
    fn starts(&self, used: &[usize]) -> Vec<Vec<f64>> {
        let points: Vec<((f64, f64), f64)> = used
            .iter()
            .map(|&i| (self.point(i), self.level(i)))
            .collect();
        const STEPS: usize = 180;
        let centre = |k: usize| {
            let turn = TAU * k as f64 / STEPS as f64;
            let ((x, y), r) = points[0];
            (x - r * turn.sin(), y - r * turn.cos())
        };
        let off: Vec<f64> = (0..STEPS)
            .map(|k| {
                let c = centre(k);
                points
                    .iter()
                    .map(|((x, y), r)| ((x - c.0).hypot(y - c.1) - r).powi(2))
                    .sum()
            })
            .collect();
        (0..STEPS)
            .filter(|&k| off[k] <= off[(k + 1) % STEPS] && off[k] < off[(k + STEPS - 1) % STEPS])
            .map(|k| {
                let c = centre(k);
                points
                    .iter()
                    .map(|((x, y), _)| (x - c.0).atan2(y - c.1))
                    .collect()
            })
            .collect()
    }

    /// How much of a speaker's direction is level with the ears.
    fn level(&self, i: usize) -> f64 {
        self.expected[i].elevation_deg.to_radians().cos()
    }

    /// The direction of speaker `i`, moved by something unknown: what fits
    /// the steps best (least squares), each less the bend of a sound that
    /// comes from near.
    fn point(&self, i: usize) -> (f64, f64) {
        let (mut xx, mut xy, mut yy, mut xm, mut ym) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (&(x, y), farther) in self.at.iter().zip(&self.farther_m) {
            let bend = 0.25 * (x * x + y * y) / self.distance_m[i].max(0.5);
            let nearer = bend - farther[i];
            xx += x * x;
            xy += x * y;
            yy += y * y;
            xm += x * nearer;
            ym += y * nearer;
        }
        let det = xx * yy - xy * xy;
        ((yy * xm - xy * ym) / det, (xx * ym - xy * xm) / det)
    }

    /// Improve on `azimuths` until nothing fits better (Levenberg–Marquardt).
    /// Beside the directions it finds what else isn't known exactly: each
    /// recording's delay, where the microphone really was, the heights, and
    /// how far away everything is.
    fn refine(&self, used: &[usize], azimuths: Vec<f64>) -> Option<Fit> {
        let (n, places) = (used.len(), self.at.len());
        let mut x = vec![0.0; 2 * n + 3 * places + 1];
        x[..n].copy_from_slice(&azimuths);
        let (mut error, mut slope, mut curve) = self.errors(used, &x);
        let mut damping = 1e-3;
        for _ in 0..60 {
            let mut damped = curve.clone();
            for (k, row) in damped.iter_mut().enumerate() {
                row[k] *= 1.0 + damping;
            }
            let step = Cholesky::of(damped)?.solve(&slope);
            let next: Vec<f64> = x.iter().zip(&step).map(|(x, s)| x - s).collect();
            let better = self.errors(used, &next);
            if better.0 <= error {
                let gain = error - better.0;
                x = next;
                (error, slope, curve) = better;
                damping = (damping / 5.0).max(1e-12);
                if gain < 1e-9 {
                    break;
                }
            } else {
                damping *= 5.0;
                if damping > 1e9 {
                    break;
                }
            }
        }
        let solver = Cholesky::of(curve)?;
        let directions = (0..n)
            .map(|k| Direction {
                azimuth_deg: turn_deg(x[k].to_degrees()),
                within_deg: solver.inverse_diagonal(k).sqrt().to_degrees(),
            })
            .collect();
        Some(Fit { directions, error })
    }

    /// The squared errors at `x`, half their gradient, and half their
    /// curvature as if the errors were linear.
    fn errors(&self, used: &[usize], x: &[f64]) -> (f64, Vec<f64>, Vec<Vec<f64>>) {
        let (n, places) = (used.len(), self.at.len());
        let size = x.len();
        let mut slope = vec![0.0; size];
        let mut curve = vec![vec![0.0; size]; size];
        let mut error = 0.0;
        let mut add = |e: f64, parts: &[(usize, f64)]| {
            error += e * e;
            for &(i, a) in parts {
                slope[i] += a * e;
                for &(j, b) in parts {
                    curve[i][j] += a * b;
                }
            }
        };
        let (heights, delays) = (n, 2 * n);
        let moved = delays + places;
        let farther = size - 1;
        for (k, &i) in used.iter().enumerate() {
            let azimuth = x[k];
            let up = self.expected[i].elevation_deg.to_radians() + x[heights + k];
            let d = self.distance_m[i] + x[farther];
            let (level, high) = (up.cos(), up.sin());
            let towards = (azimuth.sin() * level, azimuth.cos() * level, high);
            for (p, &(right, front)) in self.at.iter().enumerate() {
                let (mx, my) = (right + x[moved + 2 * p], front + x[moved + 2 * p + 1]);
                let to = (d * towards.0 - mx, d * towards.1 - my, d * towards.2);
                let r = (to.0 * to.0 + to.1 * to.1 + to.2 * to.2).sqrt().max(1e-6);
                let unit = (to.0 / r, to.1 / r, to.2 / r);
                let along = |v: (f64, f64, f64)| unit.0 * v.0 + unit.1 * v.1 + unit.2 * v.2;
                let e = r - d + x[delays + p] - self.farther_m[p][i];
                let turned = (d * towards.1, -d * towards.0, 0.0);
                let raised = (
                    -d * azimuth.sin() * high,
                    -d * azimuth.cos() * high,
                    d * level,
                );
                add(
                    e / HEARD_M,
                    &[
                        (k, along(turned) / HEARD_M),
                        (heights + k, along(raised) / HEARD_M),
                        (delays + p, 1.0 / HEARD_M),
                        (moved + 2 * p, -unit.0 / HEARD_M),
                        (moved + 2 * p + 1, -unit.1 / HEARD_M),
                        (farther, (along(towards) - 1.0) / HEARD_M),
                    ],
                );
            }
            add(
                x[heights + k] / HEIGHT_RAD,
                &[(heights + k, 1.0 / HEIGHT_RAD)],
            );
        }
        for (i, off) in x.iter().enumerate().take(farther).skip(moved) {
            add(off / PUT_M, &[(i, 1.0 / PUT_M)]);
        }
        let e = self.distance_error;
        add(x[farther] / e, &[(farther, 1.0 / e)]);
        (error, slope, curve)
    }
}

fn spread(of: impl Iterator<Item = f64>) -> f64 {
    let (lo, hi) = of.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
        (lo.min(x), hi.max(x))
    });
    hi - lo
}

/// An angle as −180..=180 degrees.
fn turn_deg(deg: f64) -> f64 {
    let turned = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if turned == -180.0 {
        180.0
    } else {
        turned
    }
}

/// A symmetric, positive definite matrix as `L Lᵀ`.
struct Cholesky(Vec<Vec<f64>>);

impl Cholesky {
    fn of(mut a: Vec<Vec<f64>>) -> Option<Self> {
        for i in 0..a.len() {
            for j in 0..=i {
                let sum: f64 = (0..j).map(|k| a[i][k] * a[j][k]).sum();
                let rest = a[i][j] - sum;
                a[i][j] = if i != j {
                    rest / a[j][j]
                } else if rest > 0.0 {
                    rest.sqrt()
                } else {
                    return None;
                };
            }
        }
        Some(Self(a))
    }

    /// The part of the solution that `L` alone gives.
    fn forward(&self, b: &[f64]) -> Vec<f64> {
        let l = &self.0;
        let mut y = b.to_vec();
        for i in 0..y.len() {
            let sum: f64 = (0..i).map(|k| l[i][k] * y[k]).sum();
            y[i] = (y[i] - sum) / l[i][i];
        }
        y
    }

    fn solve(&self, b: &[f64]) -> Vec<f64> {
        let l = &self.0;
        let mut x = self.forward(b);
        for i in (0..x.len()).rev() {
            let sum: f64 = (i + 1..x.len()).map(|k| l[k][i] * x[k]).sum();
            x[i] = (x[i] - sum) / l[i][i];
        }
        x
    }

    /// Entry `i, i` of the inverse.
    fn inverse_diagonal(&self, i: usize) -> f64 {
        let mut unit = vec![0.0; self.0.len()];
        unit[i] = 1.0;
        self.forward(&unit).iter().map(|v| v * v).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed row of numbers between −1 and 1.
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

    /// azimuth, elevation, distance
    type Stands = (f64, f64, f64);

    /// When the speakers arrive at a microphone at `at`, whose recording
    /// began `late` earlier.
    fn arrivals(room: &[Stands], at: (f64, f64), late: f64) -> Vec<f64> {
        room.iter()
            .map(|&(az, el, d)| {
                let (az, el) = (az.to_radians(), el.to_radians());
                let x = d * az.sin() * el.cos() - at.0;
                let y = d * az.cos() * el.cos() - at.1;
                let z = d * el.sin();
                late + (x * x + y * y + z * z).sqrt() / SPEED_OF_SOUND_M_S
            })
            .collect()
    }

    fn expected(layout: &[(f64, f64)]) -> Vec<Expected> {
        layout
            .iter()
            .map(|&(azimuth_deg, elevation_deg)| Expected {
                azimuth_deg,
                elevation_deg,
            })
            .collect()
    }

    /// Put the microphone at the seat, right of it and in front of it, each
    /// up to `slip` metres off, and hear each arrival up to `jitter` metres
    /// off.
    fn listen(room: &[Stands], slip: f64, jitter: f64, seed: u64) -> (Vec<f64>, Vec<Listening>) {
        let mut shaky = Shaky(seed);
        let mut hear = |at: (f64, f64), late: f64| -> Vec<f64> {
            let really = (at.0 + slip * shaky.next(), at.1 + slip * shaky.next());
            arrivals(room, really, late)
                .into_iter()
                .map(|t| t + jitter * shaky.next() / SPEED_OF_SOUND_M_S)
                .collect()
        };
        let seat = hear((0.0, 0.0), 0.31);
        let others = [((0.5, 0.0), 0.27), ((0.0, 0.5), 0.44)]
            .map(|(at, late)| Listening {
                at,
                arrivals_s: hear(at, late),
            })
            .to_vec();
        (seat, others)
    }

    const SURROUND: [Stands; 5] = [
        (-38.0, 0.0, 2.6),
        (24.0, 0.0, 2.3),
        (3.0, 0.0, 2.2),
        (-118.0, 0.0, 1.5),
        (97.0, 0.0, 1.9),
    ];
    const SURROUND_LAYOUT: [(f64, f64); 5] = [
        (-30.0, 0.0),
        (30.0, 0.0),
        (0.0, 0.0),
        (-110.0, 0.0),
        (110.0, 0.0),
    ];

    fn worst(found: &Directions, room: &[Stands]) -> f64 {
        let speakers = found.speakers.iter().zip(room);
        speakers
            .map(|(d, (az, _, _))| turn_deg(d.unwrap().azimuth_deg - az).abs())
            .fold(0.0, f64::max)
    }

    #[test]
    fn distances_follow_from_one() {
        let t = arrivals(&SURROUND, (0.0, 0.0), 0.5);
        let found = distances(&t, 2, 2.2);
        for (d, (_, _, want)) in found.iter().zip(&SURROUND) {
            assert!((d.unwrap() - want).abs() < 1e-6);
        }
        // One of them has a delay of its own, or the tape was misread.
        let found = distances(&t, 0, 0.9);
        assert_eq!(found[3], None, "it would be behind the microphone");
        assert!(found[0].is_some());
    }

    #[test]
    fn directions_are_exact_without_errors() {
        let (seat, others) = listen(&SURROUND, 0.0, 0.0, 1);
        let d: Vec<f64> = SURROUND.iter().map(|s| s.2).collect();
        let found = directions(&expected(&SURROUND_LAYOUT), &seat, &others, Some(&d)).unwrap();
        assert!(worst(&found, &SURROUND) < 0.1, "{found:?}");
        assert!(found.checked && !found.layout_decided, "{found:?}");
    }

    #[test]
    fn directions_survive_an_unsteady_hand() {
        for seed in 0..300 {
            let (seat, others) = listen(&SURROUND, 0.02, 0.01, seed);
            let found = directions(&expected(&SURROUND_LAYOUT), &seat, &others, None)
                .unwrap_or_else(|e| panic!("{seed}: {e}"));
            let off = worst(&found, &SURROUND);
            assert!(off < 10.0, "{seed}: {off}° off, {found:?}");
        }
    }

    #[test]
    fn heights_come_from_the_layout() {
        let room = [
            (-30.0, 0.0, 2.5),
            (33.0, 0.0, 2.4),
            (-50.0, 40.0, 2.9),
            (41.0, 35.0, 2.7),
            (-140.0, 38.0, 2.8),
            (128.0, 38.0, 2.6),
        ];
        let layout = [
            (-30.0, 0.0),
            (30.0, 0.0),
            (-45.0, 35.0),
            (45.0, 35.0),
            (-135.0, 35.0),
            (135.0, 35.0),
        ];
        let mut off: Vec<f64> = (0..200)
            .map(|seed| {
                let (seat, others) = listen(&room, 0.02, 0.01, seed);
                let found = directions(&expected(&layout), &seat, &others, None).unwrap();
                worst(&found, &room)
            })
            .collect();
        off.sort_by(f64::total_cmp);
        assert!(off[190] < 10.0, "{off:?}");
        assert!(off[199] < 15.0, "{off:?}");
    }

    #[test]
    fn the_layout_tells_a_pair_in_front_from_one_behind() {
        let pair = [(-26.0, 0.0, 2.4), (35.0, 0.0, 2.1)];
        for seed in 0..100 {
            let (seat, others) = listen(&pair, 0.02, 0.01, seed);
            let front = expected(&[(-30.0, 0.0), (30.0, 0.0)]);
            let found = directions(&front, &seat, &others, None).unwrap();
            assert!(found.layout_decided && !found.checked, "{found:?}");
            assert!(worst(&found, &pair) < 10.0, "{seed}: {found:?}");
        }
        // One left and one right of the seat could be either.
        let (seat, others) = listen(&pair, 0.0, 0.0, 1);
        let sides = expected(&[(-90.0, 0.0), (90.0, 0.0)]);
        let found = directions(&sides, &seat, &others, None);
        assert_eq!(found, Err(NoDirections::Ambiguous));
    }

    #[test]
    fn three_in_front_need_no_layout() {
        let room = [(-32.0, 0.0, 2.6), (29.0, 0.0, 2.3), (0.0, 0.0, 2.2)];
        let (seat, others) = listen(&room, 0.0, 0.002, 3);
        // Neither in front nor behind.
        let layout = expected(&[(-90.0, 0.0), (90.0, 0.0), (100.0, 0.0)]);
        let found = directions(&layout, &seat, &others, None).unwrap();
        assert!(!found.layout_decided, "{found:?}");
        assert!(worst(&found, &room) < 10.0, "{found:?}");
    }

    #[test]
    fn a_speaker_with_a_changing_delay_is_left_out() {
        let mut room = SURROUND.to_vec();
        room.extend([(-155.0, 0.0, 2.8), (141.0, 0.0, 2.9)]);
        let mut layout = SURROUND_LAYOUT.to_vec();
        layout.extend([(-145.0, 0.0), (145.0, 0.0)]);
        let (seat, mut others) = listen(&room, 0.0, 0.002, 5);
        others[0].arrivals_s[1] += 0.002;
        let found = directions(&expected(&layout), &seat, &others, None).unwrap();
        assert_eq!(found.speakers[1], None);
        for (i, (d, s)) in found.speakers.iter().zip(&room).enumerate() {
            if i != 1 {
                assert!((d.unwrap().azimuth_deg - s.0).abs() < 10.0, "{found:?}");
            }
        }
    }

    #[test]
    fn a_delay_that_never_changes_does_no_harm() {
        let (mut seat, mut others) = listen(&SURROUND, 0.0, 0.002, 5);
        seat[4] += 0.003;
        for other in &mut others {
            other.arrivals_s[4] += 0.003;
        }
        let found = directions(&expected(&SURROUND_LAYOUT), &seat, &others, None).unwrap();
        assert!(worst(&found, &SURROUND) < 10.0, "{found:?}");
    }

    #[test]
    fn a_microphone_put_down_wrong_is_noticed() {
        let (seat, mut others) = listen(&SURROUND, 0.0, 0.002, 5);
        let layout = expected(&SURROUND_LAYOUT);
        let mut put = |place: usize, at: (f64, f64)| {
            others[place].arrivals_s = arrivals(&SURROUND, at, 0.1);
            directions(&layout, &seat, &others, None)
        };
        assert_eq!(put(0, (-0.5, 0.0)), Err(NoDirections::SidesSwapped));
        assert_eq!(put(0, (0.1, 0.4)), Err(NoDirections::Disagree));
        assert_eq!(put(0, (0.0, 0.0)), Err(NoDirections::NotMoved));
        assert_eq!(put(0, (0.25, 0.0)), Err(NoDirections::Disagree));
        assert!(put(0, (0.5, 0.0)).is_ok());
        assert_eq!(put(1, (0.0, -0.5)), Err(NoDirections::FrontBehind));
    }

    #[test]
    fn it_takes_two_speakers_and_two_places() {
        let (seat, others) = listen(&SURROUND, 0.0, 0.0, 1);
        let layout = expected(&SURROUND_LAYOUT);
        assert_eq!(
            directions(&layout, &seat, &others[..1], None),
            Err(NoDirections::TooFewPlaces)
        );
        let left = Listening {
            at: (-0.5, 0.0),
            arrivals_s: arrivals(&SURROUND, (-0.5, 0.0), 0.2),
        };
        assert_eq!(
            directions(&layout, &seat, &[others[0].clone(), left], None),
            Err(NoDirections::TooFewPlaces)
        );
        assert_eq!(
            directions(&layout[..1], &seat[..1], &others, None),
            Err(NoDirections::TooFewSpeakers)
        );
    }

    #[test]
    fn angles_wrap() {
        assert_eq!(turn_deg(190.0), -170.0);
        assert_eq!(turn_deg(-180.0), 180.0);
        assert_eq!(turn_deg(540.0), 180.0);
    }
}
