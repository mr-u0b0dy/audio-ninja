// SPDX-License-Identifier: Apache-2.0

//! Sound for headphones: every channel plays from a loudspeaker that isn't
//! there, and reaches each ear as it would from there.
//!
//! How a sound changes on its way around a head to an ear is its HRTF
//! (head-related transfer function). A [`Head`] is where they come from:
//! measured ears ([`Ears`], from a SOFA file or the ones that are included),
//! or a formula for a head shaped like a ball ([`SphericalHeadVirtualizer`]).
//! A [`Virtualizer`] plays with either.

use std::sync::Arc;

mod ears;
mod hdf5;
mod measured;
mod sofa;
mod vector;

pub use ears::{About, Ears, Response};
pub use hdf5::Hdf5Error;
pub use measured::MeasuredVirtualizer;
pub use sofa::SofaError;

/// Headphone equalization profile
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadphoneProfile {
    /// No equalization (raw HRTF)
    Flat,
    /// Closed-back headphone compensation
    ClosedBack,
    /// Open-back headphone compensation
    OpenBack,
    /// IEM (In-Ear Monitor) compensation
    IEM,
}

/// Whose head hears what headphones play.
#[derive(Clone, Debug, Default)]
pub enum Head {
    /// A ball without ears, worked out with a formula.
    #[default]
    Sphere,
    /// Measured ears.
    Measured(Arc<Ears>),
}

impl Head {
    /// The measured ears that are included.
    pub fn standard() -> Self {
        Self::Measured(Ears::standard())
    }
}

impl PartialEq for Head {
    /// Measured ears are the same if they are from the same file, read once.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Sphere, Self::Sphere) => true,
            (Self::Measured(a), Self::Measured(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// Makes what headphones play of a number of channels, with either kind of
/// [`Head`]. State carries across blocks.
#[derive(Clone, Debug)]
pub enum Virtualizer {
    Sphere(SphericalHeadVirtualizer),
    Measured(MeasuredVirtualizer),
}

impl Virtualizer {
    /// Virtual speakers for the usual channel orders ([`virtual_speakers`]).
    pub fn new(head: &Head, rate: u32) -> Self {
        Self::in_room(head, rate, Room::default())
    }

    /// Virtual speakers where the speakers of a layout stand, one channel
    /// each, in order.
    ///
    /// Every speaker has the level it would have in a stereo pair, however
    /// many there are, so the sum can pass full scale: limit it.
    pub fn for_speakers(head: &Head, rate: u32, speakers: &[crate::SpeakerDescriptor]) -> Self {
        Self::in_room(head, rate, Room::of(speakers))
    }

    fn in_room(head: &Head, rate: u32, room: Room) -> Self {
        match head {
            Head::Sphere => Self::Sphere(SphericalHeadVirtualizer::in_room(rate, room)),
            Head::Measured(ears) => {
                Self::Measured(MeasuredVirtualizer::in_room(ears.clone(), rate, room))
            }
        }
    }

    /// Turn the virtual speakers by `degrees` (positive to the left).
    pub fn set_rotation(&mut self, degrees: f32) {
        match self {
            Self::Sphere(v) => v.set_rotation(degrees),
            Self::Measured(v) => v.set_rotation(degrees),
        }
    }

    /// Render `channels` (one slice per channel, equal lengths) to the two
    /// ears.
    pub fn process(&mut self, channels: &[Vec<f32>]) -> (Vec<f32>, Vec<f32>) {
        match self {
            Self::Sphere(v) => v.process(channels),
            Self::Measured(v) => v.process(channels),
        }
    }
}

/// Where the virtual speakers stand.
#[derive(Clone, Debug, Default)]
struct Room {
    /// Azimuth positive to the left, and elevation, of each channel's
    /// speaker; `None` for a subwoofer. The usual channel orders if this is
    /// `None`.
    speakers: Option<Vec<Option<(f32, f32)>>>,
    /// Turned by this much, positive to the left.
    rotation_deg: f32,
}

impl Room {
    fn of(speakers: &[crate::SpeakerDescriptor]) -> Self {
        let direction =
            |s: &crate::SpeakerDescriptor| (!s.is_subwoofer()).then_some((-s.azimuth, s.elevation));
        Self {
            speakers: Some(speakers.iter().map(direction).collect()),
            rotation_deg: 0.0,
        }
    }

    /// The directions of `channels` channels, and the gain of their sum.
    fn directions(&self, channels: usize) -> (Vec<Option<(f32, f32)>>, f32) {
        let mut speakers = match &self.speakers {
            Some(room) => {
                let mut room = room.clone();
                room.resize(channels, Some((0.0, 0.0)));
                room
            }
            None => virtual_speakers(channels)
                .into_iter()
                .map(|az| az.map(|az| (az, 0.0)))
                .collect(),
        };
        for (azimuth, _) in speakers.iter_mut().flatten() {
            *azimuth += self.rotation_deg;
        }
        let mains = match self.speakers {
            Some(_) => 2,
            None => speakers.iter().flatten().count().max(1),
        };
        // Low frequencies reach both ears from every speaker: keep a
        // full-scale signal in all main channels from summing far past
        // full scale.
        (speakers, 1.0 / (2.0 * mains as f32).sqrt())
    }
}

/// Head radius (m) and speed of sound (m/s) of the spherical-head model.
const HEAD_RADIUS_M: f32 = 0.0875;
const SPEED_OF_SOUND: f32 = 343.0;
/// Head-shadow parameters of the model: least high-frequency gain, and the
/// incidence angle (degrees) where it occurs.
const ALPHA_MIN: f32 = 0.1;
const THETA_MIN_DEG: f32 = 150.0;
/// The LFE channel reaches both ears at this gain.
const LFE_GAIN: f32 = 0.5;

/// Virtual loudspeaker directions (degrees, positive to the left) for the
/// usual channel orders (WAVE order for 5.1, 6.1 and 7.1); `None` marks the LFE.
pub fn virtual_speakers(channels: usize) -> Vec<Option<f32>> {
    let l = |a: f32| Some(a);
    match channels {
        1 => vec![l(0.0)],
        2 => vec![l(30.0), l(-30.0)],
        3 => vec![l(30.0), l(-30.0), l(0.0)],
        4 => vec![l(45.0), l(-45.0), l(135.0), l(-135.0)],
        5 => vec![l(30.0), l(-30.0), l(0.0), l(110.0), l(-110.0)],
        6 => vec![l(30.0), l(-30.0), l(0.0), None, l(110.0), l(-110.0)],
        7 => vec![
            l(30.0),
            l(-30.0),
            l(0.0),
            None,
            l(180.0),
            l(110.0),
            l(-110.0),
        ],
        8 => vec![
            l(30.0),
            l(-30.0),
            l(0.0),
            None,
            l(150.0),
            l(-150.0),
            l(90.0),
            l(-90.0),
        ],
        // Unknown orders: everything from the front centre.
        n => vec![l(0.0); n],
    }
}

/// One ear's path from one virtual speaker: a delay and the head shadow.
#[derive(Clone, Debug)]
struct EarPath {
    /// Delay in samples (fractional).
    delay: f32,
    /// One-pole, one-zero head-shadow filter: y = b0·x + b1·x₋₁ − a1·y₋₁.
    b0: f32,
    b1: f32,
    a1: f32,
    x1: f32,
    y1: f32,
}

impl EarPath {
    /// The path to an ear for sound arriving `incidence` degrees off the
    /// ear's axis (0 = straight into the ear, 180 = from the far side).
    fn new(incidence_deg: f32, rate: u32) -> Self {
        let theta = incidence_deg.to_radians();
        let a_over_c = HEAD_RADIUS_M / SPEED_OF_SOUND;
        // Woodworth's path difference, offset to be non-negative.
        let t = if theta < std::f32::consts::FRAC_PI_2 {
            -a_over_c * theta.cos()
        } else {
            a_over_c * (theta - std::f32::consts::FRAC_PI_2)
        };
        let delay = (t + a_over_c) * rate as f32;
        // Head shadow: unity at low frequencies, `alpha` at high.
        let alpha = (1.0 + ALPHA_MIN / 2.0)
            + (1.0 - ALPHA_MIN / 2.0) * (incidence_deg / THETA_MIN_DEG * 180.0).to_radians().cos();
        let beta = 2.0 / a_over_c; // 2·ω0
        let k = 2.0 * rate as f32; // bilinear transform
        let norm = k + beta;
        Self {
            delay,
            b0: (alpha * k + beta) / norm,
            b1: (beta - alpha * k) / norm,
            a1: (beta - k) / norm,
            x1: 0.0,
            y1: 0.0,
        }
    }

    fn filter(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 - self.a1 * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

/// Headphone virtualizer: each input channel plays from a virtual
/// loudspeaker, reaching each ear through a spherical-head model (the
/// structural model of Brown and Duda, 1998: Woodworth's interaural delay
/// and a one-pole head-shadow filter per ear). There is no pinna, so front,
/// back and heights sound alike: [`MeasuredVirtualizer`] has them.
///
/// State carries across blocks, so a stream can be processed in any block
/// sizes without clicks or lost tails.
#[derive(Clone, Debug)]
pub struct SphericalHeadVirtualizer {
    rate: u32,
    /// Per input channel: (left ear, right ear), or `None` for the LFE.
    paths: Vec<Option<(EarPath, EarPath)>>,
    /// Recent input per channel, for the delays; `HISTORY` long, circular.
    history: Vec<Vec<f32>>,
    at: usize,
    gain: f32,
    room: Room,
}

/// Longest delay is about 0.66 ms (32 samples at 48 kHz); 256 covers 192 kHz.
const HISTORY: usize = 256;

impl SphericalHeadVirtualizer {
    pub fn new(rate: u32) -> Self {
        Self::in_room(rate, Room::default())
    }

    /// Virtual speakers where the speakers of a layout stand, one channel
    /// each, in order. The sphere has no pinna: a height changes the delay
    /// and shadow between the ears, but is not heard as above.
    ///
    /// Every speaker has the level it would have in a stereo pair, however
    /// many there are, so the sum can pass full scale: limit it.
    pub fn for_speakers(rate: u32, speakers: &[crate::SpeakerDescriptor]) -> Self {
        Self::in_room(rate, Room::of(speakers))
    }

    fn in_room(rate: u32, room: Room) -> Self {
        Self {
            rate,
            paths: Vec::new(),
            history: Vec::new(),
            at: 0,
            gain: 1.0,
            room,
        }
    }

    /// Turn the virtual speakers by `degrees` (positive to the left).
    pub fn set_rotation(&mut self, degrees: f32) {
        self.room.rotation_deg = degrees;
        self.paths.clear(); // rebuilt for the next block
    }

    fn configure(&mut self, channels: usize) {
        let (speakers, gain) = self.room.directions(channels);
        self.gain = gain;
        self.paths = speakers
            .into_iter()
            .map(|direction| {
                direction.map(|(az, el)| {
                    let incidence = |ear: f32| {
                        let d = (az - ear).rem_euclid(360.0);
                        let d = if d > 180.0 { 360.0 - d } else { d };
                        if el == 0.0 {
                            return d;
                        }
                        let cos = el.to_radians().cos() * d.to_radians().cos();
                        cos.clamp(-1.0, 1.0).acos().to_degrees()
                    };
                    (
                        EarPath::new(incidence(90.0), self.rate),
                        EarPath::new(incidence(-90.0), self.rate),
                    )
                })
            })
            .collect();
        self.history = vec![vec![0.0; HISTORY]; channels];
        self.at = 0;
    }

    /// Render `channels` (one slice per channel, equal lengths) to the two
    /// ears.
    pub fn process(&mut self, channels: &[Vec<f32>]) -> (Vec<f32>, Vec<f32>) {
        if self.paths.len() != channels.len() {
            self.configure(channels.len());
        }
        let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        for i in 0..frames {
            let at = (self.at + i) % HISTORY;
            let (mut l, mut r) = (0.0, 0.0);
            for (c, ch) in channels.iter().enumerate() {
                let x = ch[i];
                self.history[c][at] = x;
                match &mut self.paths[c] {
                    Some((pl, pr)) => {
                        let hl = delayed(&self.history[c], at, pl.delay);
                        let hr = delayed(&self.history[c], at, pr.delay);
                        l += pl.filter(hl);
                        r += pr.filter(hr);
                    }
                    None => {
                        l += LFE_GAIN * x;
                        r += LFE_GAIN * x;
                    }
                }
            }
            left[i] = l * self.gain;
            right[i] = r * self.gain;
        }
        self.at = (self.at + frames) % HISTORY;
        (left, right)
    }
}

/// `history` read `delay` samples before index `at` (linear interpolation).
fn delayed(history: &[f32], at: usize, delay: f32) -> f32 {
    let whole = delay.floor();
    let frac = delay - whole;
    let n = history.len();
    let i0 = (at + n - whole as usize % n) % n;
    let i1 = (i0 + n - 1) % n;
    history[i0] * (1.0 - frac) + history[i1] * frac
}
