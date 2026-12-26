// SPDX-License-Identifier: Apache-2.0

//! When each frame is heard.
//!
//! The sender numbers its frames (RTP time) and says about once a second
//! which one is heard at what time on its own clock. We ask it for the
//! time every few seconds, NTP style, to turn that into ours.

use std::collections::VecDeque;

use super::packets::{ns_to_ntp, ntp_to_ns, Sync, TimingReply};
use crate::clock::{ClockEstimator, SyncSample};

/// When the first frame is heard if the sender does not say, after it
/// arrives: what senders usually ask for. Some only say a second after they
/// start (PipeWire), so it must be longer than that.
const DEFAULT_DELAY_NS: i64 = 2_000_000_000;
/// The longest delay a sender may ask for.
const MAX_DELAY_SECONDS: u32 = 10;
/// A sync packet says what is heard as it is sent. If the clocks say it
/// was sent this long before or after it arrived, they are not to be
/// trusted.
const MAX_SYNC_ERROR_NS: i64 = 500_000_000;
/// Time requests kept until they are answered.
const MAX_PENDING: usize = 8;

pub struct Timeline {
    rate: u32,
    clock: ClockEstimator,
    /// (as sent, our time) of requests under way.
    pending: VecDeque<(u64, i64)>,
    /// This frame is heard at this time, ns on our clock.
    anchor: Option<(u32, i64)>,
}

impl Timeline {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate.max(1),
            clock: ClockEstimator::new(20),
            pending: VecDeque::new(),
            anchor: None,
        }
    }

    /// The time to put in a request sent at `now` (ns).
    pub fn request(&mut self, now: i64) -> u64 {
        let ntp = ns_to_ntp(now);
        if self.pending.len() == MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back((ntp, now));
        ntp
    }

    /// The sender's answer, which arrived at `now`. False if it answers
    /// nothing we asked.
    pub fn on_reply(&mut self, reply: &TimingReply, now: i64) -> bool {
        let Some(i) = self.pending.iter().position(|(n, _)| *n == reply.origin) else {
            return false;
        };
        let Some((_, t1)) = self.pending.remove(i) else {
            return false;
        };
        self.clock.add(SyncSample {
            t1,
            t2: ntp_to_ns(reply.received),
            t3: ntp_to_ns(reply.transmitted),
            t4: now,
        })
    }

    pub fn on_sync(&mut self, sync: &Sync, now: i64) {
        // How far ahead of what is heard the sender sends.
        if sync.next.wrapping_sub(sync.heard) > self.rate.saturating_mul(MAX_DELAY_SECONDS) {
            return;
        }
        let at = self
            .clock
            .to_local(ntp_to_ns(sync.ntp))
            .filter(|at| (at.saturating_sub(now)).abs() <= MAX_SYNC_ERROR_NS)
            // Without its clock: as it arrives, late by the network's delay.
            .unwrap_or(now);
        self.anchor = Some((sync.heard, at));
    }

    /// The first packet after a start or flush: a guess until a sync comes.
    pub fn on_audio(&mut self, rtp_time: u32, now: i64) {
        if self.anchor.is_none() {
            self.anchor = Some((rtp_time, now + DEFAULT_DELAY_NS));
        }
    }

    /// Forget where the sender was (it flushed), but not its clock.
    pub fn flush(&mut self) {
        self.anchor = None;
    }

    /// When the frame is heard, ns on our clock.
    pub fn heard_at(&self, rtp_time: u32) -> Option<i64> {
        let (frame, at) = self.anchor?;
        let ahead = i64::from(rtp_time.wrapping_sub(frame) as i32);
        Some(at + ahead * 1_000_000_000 / i64::from(self.rate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000_000_000;
    const MS: i64 = 1_000_000;

    #[test]
    fn test_uses_the_senders_clock() {
        // The sender's clock is 1000 s ahead; each way takes 2 ms.
        let theirs = |ours: i64| ns_to_ntp(ours + 1000 * S);
        let mut t = Timeline::new(44_100);
        for i in 0..4 {
            let now = 5 * S + i * 100 * MS;
            let origin = t.request(now);
            let there = theirs(now + 2 * MS);
            let reply = TimingReply {
                origin,
                received: there,
                transmitted: there,
            };
            assert!(t.on_reply(&reply, now + 4 * MS));
            assert!(!t.on_reply(&reply, now + 4 * MS), "answered once");
        }
        // Sent at 6 s, arrives 90 ms late: the time in it counts.
        let near_wrap = u32::MAX - 100;
        t.on_sync(
            &Sync {
                heard: near_wrap,
                ntp: theirs(6 * S),
                next: near_wrap.wrapping_add(88_200),
            },
            6 * S + 90 * MS,
        );
        let at = t.heard_at(near_wrap.wrapping_add(44_100)).unwrap();
        assert!((at - 7 * S).abs() < MS, "{at}");
    }

    #[test]
    fn test_works_without_the_senders_clock() {
        let mut t = Timeline::new(1000);
        assert_eq!(t.heard_at(0), None);
        t.on_audio(500, S);
        t.on_audio(900, S);
        assert_eq!(t.heard_at(500), Some(3 * S), "a guess");
        let sync = Sync {
            heard: 500,
            ntp: 42,
            next: 2_500,
        };
        t.on_sync(&sync, S);
        assert_eq!(t.heard_at(1_500), Some(2 * S));
        // An absurd one changes nothing.
        t.on_sync(
            &Sync {
                heard: 9_000,
                ..sync
            },
            S,
        );
        assert_eq!(t.heard_at(1_500), Some(2 * S));
        t.flush();
        assert_eq!(t.heard_at(1_500), None);
    }
}
