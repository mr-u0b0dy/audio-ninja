// SPDX-License-Identifier: Apache-2.0

//! Network speakers that ask for what they hear: one layout channel, a
//! stereo mix or a headphone mix (see [`audio_ninja::listener`]).
//!
//! They are fed next to the sinks and are none of them: the room does not
//! notice when one joins or leaves, and nothing about them is saved. Each
//! distinct request is mixed once, however many listeners share it, and only
//! while there is one.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use audio_ninja::hrtf::Head;
use audio_ninja::listener::{ListenerMix, ListenerRequest, RenderMode};
use audio_ninja::room_noise::PlayedOn;
use audio_ninja::sink::rtp::{self, Listener, RtpServer};
use audio_ninja::sink::{time_origin, SinkShared, SpeakerSink};
use audio_ninja::{AudioBlock, SpeakerDescriptor};

use super::outputs::write_block;
use super::FLUSH_TIMEOUT;

/// Speakers that ask for something now. None if network speakers are off.
pub(super) fn asking() -> Vec<Listener> {
    rtp::installed().map_or_else(Vec::new, |s| s.listeners())
}

/// The sink id of the speaker `id`.
pub(super) fn sink_id(id: &str) -> String {
    format!("{}{id}", rtp::PREFIX)
}

struct Feed {
    listener: Listener,
    sink: Box<dyn SpeakerSink>,
}

struct Mix {
    request: ListenerRequest,
    mix: ListenerMix,
    block: AudioBlock,
}

/// What the bed is, for making mixes of it.
pub(super) struct Bed {
    /// Where each of its channels plays.
    pub(super) speakers: Vec<SpeakerDescriptor>,
    /// It is a headphone render already.
    pub(super) ears: bool,
    /// Whose ears a headphone mix is for.
    pub(super) head: Head,
}

/// The open listeners and the mixes they need.
#[derive(Default)]
pub(super) struct Listeners {
    feeds: Vec<Feed>,
    mixes: Vec<Mix>,
}

impl Listeners {
    pub(super) fn is_empty(&self) -> bool {
        self.feeds.is_empty()
    }

    fn shared(&self) -> impl Iterator<Item = &Arc<SinkShared>> {
        self.feeds.iter().map(|f| f.sink.shared())
    }

    /// Feed exactly `wanted`: listeners that stay keep what they have
    /// queued. New ones start `like` the master sink is, running or not.
    /// Returns true if any joined or left.
    pub(super) fn update(&mut self, wanted: Vec<Listener>, rate: u32, like: &SinkShared) -> bool {
        let same = |f: &Feed, l: &Listener| {
            f.listener.id == l.id && f.listener.request == l.request && f.sink.sample_rate() == rate
        };
        let before = self.feeds.len();
        self.feeds.retain(|f| wanted.iter().any(|l| same(f, l)));
        let mut changed = self.feeds.len() != before;
        let Some(server) = rtp::installed() else {
            return changed;
        };
        for l in wanted {
            match self.feeds.iter_mut().find(|f| same(f, &l)) {
                Some(f) => f.listener.name = l.name,
                None => {
                    let sink = open(server, &l, rate, like);
                    self.feeds.push(Feed { listener: l, sink });
                    changed = true;
                }
            }
        }
        changed
    }

    /// Make the mixes the listeners need of `bed`. With `keep`, mixes there
    /// are already carry on: the bed has not changed.
    pub(super) fn mix(&mut self, bed: &Bed, rate: u32, keep: bool) {
        let mut old = std::mem::take(&mut self.mixes);
        if !keep {
            old.clear();
        }
        for f in &self.feeds {
            let request = &f.listener.request;
            if self.mixes.iter().any(|m| m.request == *request) {
                continue;
            }
            let there = old.iter().position(|m| m.request == *request);
            self.mixes.push(match there {
                Some(i) => old.swap_remove(i),
                None => Mix {
                    request: request.clone(),
                    mix: ListenerMix::new(request, &bed.speakers, bed.ears, &bed.head, rate),
                    block: AudioBlock::silence(0, 0, rate),
                },
            });
        }
    }

    /// Send everyone what they ask for, due at `pts`: a mix of `bed`, or one
    /// channel of `room`, which is the bed as the room's speakers play it.
    /// `finish` works on each block before it goes out.
    pub(super) fn write(
        &mut self,
        bed: &AudioBlock,
        room: &AudioBlock,
        pts: i64,
        scratch: &mut Vec<f32>,
        finish: impl Fn(&mut AudioBlock),
    ) {
        for m in &mut self.mixes {
            let from = if m.request.mode.is_mix() { bed } else { room };
            m.mix.process(from, &mut m.block);
            finish(&mut m.block);
            for f in &mut self.feeds {
                if f.listener.request == m.request {
                    write_block(f.sink.as_mut(), &m.block, pts, scratch);
                }
            }
        }
    }

    /// What was just written, but for headphones.
    pub(super) fn played(&self) -> impl Iterator<Item = PlayedOn> + '_ {
        self.mixes
            .iter()
            .filter(|m| m.request.mode != RenderMode::Binaural)
            .map(|m| PlayedOn {
                output: m.request.mode.to_string(),
                behind_ns: 0,
                channels: m.block.channels.clone(),
            })
    }

    /// Whether somebody asks for the channel of layout speaker `id`.
    pub(super) fn plays(&self, id: &str) -> bool {
        self.feeds
            .iter()
            .any(|f| matches!(&f.listener.request.mode, RenderMode::Channel(c) if c == id))
    }

    /// Whether speaker `id` hears what it asked for; `None` if it is not fed.
    pub(super) fn is_heard(&self, id: &str) -> Option<bool> {
        let f = self.feeds.iter().find(|f| f.listener.id == id)?;
        let m = self
            .mixes
            .iter()
            .find(|m| m.request == f.listener.request)?;
        Some(m.mix.is_heard())
    }

    /// Underruns and send errors of speaker `id`.
    pub(super) fn counters(&self, id: &str) -> (u64, u64) {
        self.feeds
            .iter()
            .find(|f| f.listener.id == id)
            .map_or((0, 0), |f| {
                let sh = f.sink.shared();
                (
                    sh.underruns.load(Ordering::Relaxed),
                    sh.device_errors.load(Ordering::Relaxed),
                )
            })
    }

    pub(super) fn set_running(&self, on: bool) {
        self.shared().for_each(|sh| run(sh, on));
    }

    pub(super) fn set_draining(&self, on: bool) {
        self.shared()
            .for_each(|sh| sh.draining.store(on, Ordering::Release));
    }

    pub(super) fn end_of_stream(&mut self) {
        self.feeds.iter_mut().for_each(|f| f.sink.end_of_stream());
    }

    pub(super) fn flush(&self) -> bool {
        self.shared().all(|sh| sh.flush_and_wait(FLUSH_TIMEOUT))
    }

    pub(super) fn lead_ns(&self) -> i64 {
        let leads = self.feeds.iter().map(|f| f.sink.lead_ns());
        leads.max().unwrap_or(0)
    }
}

fn run(sh: &SinkShared, on: bool) {
    if on {
        let since = time_origin().elapsed().as_nanos() as i64;
        sh.running_since_ns.store(since.max(1), Ordering::Release);
    }
    sh.running.store(on, Ordering::Release);
}

fn open(server: &RtpServer, l: &Listener, rate: u32, like: &SinkShared) -> Box<dyn SpeakerSink> {
    let sink = server.open_listener(&l.id, l.request.clone(), rate);
    let sh = sink.shared();
    sh.draining
        .store(like.draining.load(Ordering::Acquire), Ordering::Release);
    run(sh, like.running.load(Ordering::Acquire));
    Box::new(sink)
}
