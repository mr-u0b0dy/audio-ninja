// SPDX-License-Identifier: Apache-2.0

//! Plays channels through measured ears.

use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::{Ears, Response, Room, LFE_GAIN};

/// Headphone virtualizer: each input channel plays from a virtual
/// loudspeaker, reaching each ear as measured [`Ears`] have it from there.
///
/// It convolves with overlap-add, all channels in one go: the sum for both
/// ears is made from spectra, so a channel costs half a transform and two
/// multiplications for each frequency, however long the filters are. The
/// sound comes out in the block it went in, with the 0.5 ms (and 12 samples)
/// it takes to the middle of the head.
///
/// State carries across blocks of any size. When the room turns, the new
/// filters fade in over the next block.
#[derive(Clone)]
pub struct MeasuredVirtualizer {
    ears: Arc<Ears>,
    rate: u32,
    room: Room,
    channels: usize,
    filters: Vec<PairFilter>,
    /// The filters used until the last change, to fade from.
    before: Vec<PairFilter>,
    /// The filters are for another room than this one.
    stale: bool,
    engine: Option<Engine>,
}

/// The filters of two channels, as factors for the spectrum `Z` of first +
/// i·second: `Z·direct + conj(Z reversed)·mirrored` is left + i·right.
#[derive(Clone)]
struct PairFilter {
    direct: Vec<Complex32>,
    mirrored: Vec<Complex32>,
}

#[derive(Clone)]
struct Engine {
    forward: Arc<dyn Fft<f32>>,
    back: Arc<dyn Fft<f32>>,
    /// Most samples in one transform.
    most: usize,
    spectrum: Vec<Complex32>,
    sum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    /// What is still to come of the sound so far: left + i·right.
    tail: Vec<Complex32>,
}

impl std::fmt::Debug for MeasuredVirtualizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeasuredVirtualizer")
            .field("ears", self.ears.about())
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl MeasuredVirtualizer {
    /// Virtual speakers for the usual channel orders
    /// ([`super::virtual_speakers`]).
    pub fn new(ears: Arc<Ears>, rate: u32) -> Self {
        Self::in_room(ears, rate, Room::default())
    }

    pub(super) fn in_room(ears: Arc<Ears>, rate: u32, room: Room) -> Self {
        Self {
            ears,
            rate,
            room,
            channels: 0,
            filters: Vec::new(),
            before: Vec::new(),
            stale: true,
            engine: None,
        }
    }

    /// Turn the virtual speakers by `degrees` (positive to the left).
    pub fn set_rotation(&mut self, degrees: f32) {
        if self.room.rotation_deg != degrees {
            self.room.rotation_deg = degrees;
            self.stale = true;
        }
    }

    fn configure(&mut self, channels: usize) {
        let (directions, gain) = self.room.directions(channels);
        let mut planner = FftPlanner::new();
        // Every channel as left + i·right.
        let impulses: Vec<Vec<Complex32>> = directions
            .iter()
            .map(|direction| match direction {
                Some((azimuth, elevation)) => {
                    let response = self.ears.towards(*azimuth, *elevation);
                    let [left, right] = response.impulses(self.rate, &mut planner);
                    let both = left.iter().zip(&right);
                    both.map(|(l, r)| Complex32::new(*l, *r) * gain).collect()
                }
                None => {
                    let mut lfe = vec![Complex32::default(); Response::centre(self.rate) + 1];
                    lfe[Response::centre(self.rate)] = Complex32::new(1.0, 1.0) * LFE_GAIN * gain;
                    lfe
                }
            })
            .collect();
        let longest = impulses.iter().map(Vec::len).max().unwrap_or(1);
        // The length is the same for every direction at one rate, so the
        // engine of the last room fits, with what is still to come of it.
        let n = (4 * longest).next_power_of_two().max(1024);
        if self.engine.as_ref().is_none_or(|e| e.tail.len() != n) {
            let (forward, back) = (planner.plan_fft_forward(n), planner.plan_fft_inverse(n));
            let scratch = forward
                .get_inplace_scratch_len()
                .max(back.get_inplace_scratch_len());
            let empty = || vec![Complex32::default(); n];
            self.engine = Some(Engine {
                forward,
                back,
                most: n + 1 - longest,
                spectrum: empty(),
                sum: empty(),
                scratch: vec![Complex32::default(); scratch],
                tail: empty(),
            });
            self.filters.clear();
        }
        let forward = planner.plan_fft_forward(n);
        let filter = |impulse: Option<&Vec<Complex32>>| {
            let mut h = vec![Complex32::default(); n];
            if let Some(impulse) = impulse {
                h[..impulse.len()].copy_from_slice(impulse);
                forward.process(&mut h);
            }
            h
        };
        // The transform back doesn't divide by its length.
        let half = 0.5 / n as f32;
        let filters = impulses
            .chunks(2)
            .map(|pair| {
                let (a, b) = (filter(pair.first()), filter(pair.get(1)));
                let i = Complex32::i();
                let each = || a.iter().zip(&b);
                PairFilter {
                    direct: each().map(|(a, b)| (a - i * b) * half).collect(),
                    mirrored: each().map(|(a, b)| (a + i * b) * half).collect(),
                }
            })
            .collect();
        let before = std::mem::replace(&mut self.filters, filters);
        self.before = if self.channels == channels {
            before
        } else {
            Vec::new()
        };
        self.channels = channels;
        self.stale = false;
    }

    /// Render `channels` (one slice per channel, equal lengths) to the two
    /// ears.
    pub fn process(&mut self, channels: &[Vec<f32>]) -> (Vec<f32>, Vec<f32>) {
        if self.stale || self.channels != channels.len() {
            self.configure(channels.len());
        }
        let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
        let (mut left, mut right) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
        let Some(engine) = &mut self.engine else {
            return (left, right);
        };
        let mut from = 0;
        while from < frames {
            let part = from..frames.min(from + engine.most);
            engine.sum.fill(Complex32::default());
            if self.before.is_empty() {
                engine.add(channels, part.clone(), &self.filters, |_| 1.0);
            } else {
                // All that goes in from now on goes through the new filters,
                // after a fade over this block.
                let share = |i: usize| (i as f32 + 0.5) / frames as f32;
                engine.add(channels, part.clone(), &self.filters, share);
                engine.add(channels, part.clone(), &self.before, |i| 1.0 - share(i));
            }
            engine.finish(part.len(), &mut left, &mut right);
            from = part.end;
        }
        if frames > 0 {
            self.before.clear();
        }
        (left, right)
    }
}

impl Engine {
    /// Add the samples `part` of all channels, each with its `gain`, through
    /// `filters` to the sum.
    fn add(
        &mut self,
        channels: &[Vec<f32>],
        part: std::ops::Range<usize>,
        filters: &[PairFilter],
        gain: impl Fn(usize) -> f32,
    ) {
        let n = self.spectrum.len();
        for (pair, filter) in channels.chunks(2).zip(filters) {
            let first = &pair[0][part.clone()];
            let second = pair.get(1).map(|c| &c[part.clone()]);
            self.spectrum.fill(Complex32::default());
            for (i, z) in self.spectrum[..part.len()].iter_mut().enumerate() {
                let (a, b) = (first[i], second.map_or(0.0, |s| s[i]));
                *z = Complex32::new(a, b) * gain(part.start + i);
            }
            self.forward
                .process_with_scratch(&mut self.spectrum, &mut self.scratch);
            let z = &self.spectrum;
            self.sum[0] += z[0] * filter.direct[0] + z[0].conj() * filter.mirrored[0];
            let reversed = z[1..].iter().rev();
            let factors = filter.direct[1..].iter().zip(&filter.mirrored[1..]);
            for (((sum, z), m), (d, c)) in self.sum[1..n]
                .iter_mut()
                .zip(&z[1..])
                .zip(reversed)
                .zip(factors)
            {
                *sum += z * d + m.conj() * c;
            }
        }
    }

    /// Turn the sum into sound: `frames` of it come out, the rest waits.
    fn finish(&mut self, frames: usize, left: &mut Vec<f32>, right: &mut Vec<f32>) {
        self.back
            .process_with_scratch(&mut self.sum, &mut self.scratch);
        for (t, s) in self.tail.iter_mut().zip(&self.sum) {
            *t += s;
        }
        left.extend(self.tail[..frames].iter().map(|t| t.re));
        right.extend(self.tail[..frames].iter().map(|t| t.im));
        self.tail.copy_within(frames.., 0);
        let n = self.tail.len();
        self.tail[n - frames..].fill(Complex32::default());
    }
}
