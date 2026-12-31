// SPDX-License-Identifier: Apache-2.0

//! From what was played and what a microphone heard to how much louder the
//! music should be.

use std::collections::VecDeque;

use super::{
    ArrivalClock, Boost, Lift, Reel, RoomLevels, RoomListener, BLOCK, BLOCK_SECONDS,
    MAX_REFERENCES, RATE,
};
use crate::resample::Resampler;
use crate::AudioBlock;

/// One block as it went to the outputs.
#[derive(Clone, Debug)]
pub struct Played {
    /// When its first frame is due, on the engine's clock.
    pub pts_ns: i64,
    pub rate: u32,
    /// The volume in it, as a gain, and the boost, in dB.
    pub volume: f32,
    pub boost_db: f32,
    pub outputs: Vec<PlayedOn>,
}

/// What one output plays.
#[derive(Clone, Debug)]
pub struct PlayedOn {
    pub output: String,
    /// How much later than the rest it plays.
    pub behind_ns: i64,
    pub channels: Vec<Vec<f32>>,
}

/// Some outputs play a little earlier than they say.
const EARLY_NS: i64 = 40_000_000;
/// Music this far below the noise is not heard at all, dB.
const UNHEARD_DB: f32 = -20.0;
/// Longest a microphone's sound waits to learn what was played.
const LONGEST_WAIT: usize = RATE as usize / 2;
/// Volume and boost of the blocks of the last seconds.
const MARKS: usize = 256;

/// Listens to the room while something plays, and says how much louder it
/// should be.
pub struct RoomFollower {
    listener: RoomListener,
    boost: Boost,
    lift: Lift,
    most_db: f32,
    reel: Reel,
    /// The channels of the reel: which output and channel, how much later.
    channels: Vec<(String, usize, i64)>,
    marks: VecDeque<(i64, f32, f32)>,
    resampler: Resampler,
    mic_rate: u32,
    clock: ArrivalClock,
    /// What the microphone heard and nobody has looked at, at [`RATE`], and
    /// the number of its first sample.
    waiting: VecDeque<f32>,
    first: u64,
}

impl RoomFollower {
    pub fn new(mic_rate: u32) -> Self {
        Self {
            listener: RoomListener::new(0),
            boost: Boost::default(),
            lift: Lift::default(),
            most_db: 0.0,
            reel: Reel::default(),
            channels: Vec::new(),
            marks: VecDeque::new(),
            resampler: Resampler::new(mic_rate, RATE, 1),
            mic_rate,
            clock: ArrivalClock::new(mic_rate),
            waiting: VecDeque::new(),
            first: 0,
        }
    }

    /// What may be made louder, and by how much at most, dB.
    pub fn set(&mut self, lift: Lift, most_db: f32) {
        self.lift = lift;
        self.most_db = most_db;
    }

    /// The microphone was opened again, at this rate.
    pub fn microphone_opened(&mut self, rate: u32) {
        self.mic_rate = rate;
        self.listener.restart(self.listener.references());
        self.start_clock();
    }

    fn start_clock(&mut self) {
        self.clock = ArrivalClock::new(self.mic_rate);
        self.resampler = Resampler::new(self.mic_rate, RATE, 1);
        self.waiting.clear();
        self.first = 0;
    }

    /// Nothing plays any more; what was to come won't.
    pub fn stopped(&mut self) {
        self.reel.clear();
        self.marks.clear();
    }

    /// A block went to the outputs.
    pub fn played(&mut self, block: &Played) {
        let frames = |o: &PlayedOn| o.channels.first().map_or(0, Vec::len);
        let channels: Vec<_> = block
            .outputs
            .iter()
            .flat_map(|o| {
                let channel = |c| (o.output.clone(), c, o.behind_ns);
                (0..o.channels.len()).map(channel)
            })
            .collect();
        if channels != self.channels {
            self.channels = channels;
            self.stopped();
            self.listener.restart(self.channels.len());
        }
        if self.channels.is_empty() || block.outputs.iter().all(|o| frames(o) == 0) {
            return;
        }
        let samples: Vec<&[f32]> = block
            .outputs
            .iter()
            .flat_map(|o| o.channels.iter().map(Vec::as_slice))
            .collect();
        self.reel
            .push(block.pts_ns, block.rate, samples.into_iter());
        while self.marks.back().is_some_and(|m| m.0 >= block.pts_ns) {
            self.marks.pop_back();
        }
        if self.marks.len() == MARKS {
            self.marks.pop_front();
        }
        self.marks
            .push_back((block.pts_ns, block.volume, block.boost_db));
    }

    /// The microphone has delivered `samples` by `now_ns`.
    pub fn heard(&mut self, samples: Vec<f32>, now_ns: i64) {
        if samples.is_empty() {
            return;
        }
        if !self.clock.arrived(samples.len(), now_ns) {
            self.listener.restart(self.listener.references());
            self.start_clock();
            return;
        }
        let block = AudioBlock {
            sample_rate: self.mic_rate,
            channels: vec![samples],
        };
        let block = self.resampler.process(&block);
        self.waiting.extend(&block.channels[0]);
        let length = (BLOCK as i64 * 1_000_000_000) / i64::from(RATE);
        while self.waiting.len() >= BLOCK {
            let own = self.first * u64::from(self.mic_rate) / u64::from(RATE);
            let from = self.clock.time_ns(own) + EARLY_NS;
            let known = self.reel.channels() > 0 && self.reel.end_ns() >= from + length;
            if !known && self.waiting.len() < LONGEST_WAIT {
                break;
            }
            let heard: Vec<f32> = self.waiting.drain(..BLOCK).collect();
            self.first += BLOCK as u64;
            if known {
                self.listen(&heard, from);
            }
        }
    }

    fn listen(&mut self, heard: &[f32], from: i64) {
        let mark = self.marks.iter().rev().find(|m| m.0 <= from);
        let Some(&(_, volume, boost_db)) = mark else {
            return;
        };
        // Nothing can be learnt from silence, nor is it to be made louder.
        if volume <= 0.0 {
            return;
        }
        let mut played = vec![vec![0.0; BLOCK]; self.listener.references()];
        for (c, (_, _, behind)) in self.channels.iter().enumerate() {
            let read = self.reel.read(c, from - behind, BLOCK);
            for (sum, x) in played[c % MAX_REFERENCES].iter_mut().zip(read) {
                *sum += x;
            }
        }
        self.listener
            .listen(heard, &played, volume, (self.lift, boost_db));
        if let Some(needed) = self.listener.needed_db() {
            let room = (-20.0 * volume.log10()).max(0.0);
            let most = self.most_db.min(room);
            let needed = if self.hears_music() { needed } else { 0.0 };
            self.boost.follow(needed, BLOCK_SECONDS, most);
        }
    }

    /// The microphone hears what plays. In another room it doesn't, and what
    /// it hears says nothing about this one.
    pub fn hears_music(&self) -> bool {
        self.levels()
            .and_then(|l| l.music_above_db)
            .is_none_or(|db| db > UNHEARD_DB)
    }

    /// How much louder the music should be, dB.
    pub fn boost_db(&self) -> f32 {
        self.boost.db()
    }

    /// By how much it should be louder now, whatever the limits are, dB.
    pub fn needed_db(&self) -> Option<f32> {
        self.listener.needed_db()
    }

    /// `None` until enough was heard.
    pub fn levels(&self) -> Option<RoomLevels> {
        self.listener.levels()
    }
}
