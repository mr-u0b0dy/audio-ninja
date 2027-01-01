// SPDX-License-Identifier: Apache-2.0

//! Keeps an estimate of the daemon's clock, one question a second.

use audio_ninja_proto::clock::{ClockEstimator, SyncSample};
use audio_ninja_proto::timesync::{PacketKind, TimeSyncPacket, PACKET_LEN};

/// Questions asked quickly when nothing is known, and the time between them.
const BURST: u32 = 8;
const BURST_NS: i64 = 30_000_000;
const INTERVAL_NS: i64 = 1_000_000_000;
/// An answer that takes longer is no use.
const TIMEOUT_NS: i64 = 500_000_000;
/// An answer this far from what the estimate says, and a few more like it, mean that the daemon has started again and
/// counts from another moment.
const JUMP_NS: i64 = 100_000_000;
const JUMPS: u32 = 3;
/// Answers the estimate is made from. Half of what a computer keeps, to take half the time.
const WINDOW: usize = 32;

/// The daemon's clock for the next second or two, as the thread that plays needs it: no more than a multiplication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// A moment on the board's clock, and how far the daemon's is ahead of it then.
    at: i64,
    offset: i64,
    /// How much faster the daemon's clock runs, in billionths.
    rate: i64,
}

impl Line {
    /// What the daemon's clock reads when the board's reads `local`.
    pub fn to_daemon(self, local: i64) -> i64 {
        let since = local.saturating_sub(self.at);
        let drift = i128::from(since) * i128::from(self.rate) / 1_000_000_000;
        local
            .saturating_add(self.offset)
            .saturating_add(drift as i64)
    }
}

pub struct Sync {
    estimator: ClockEstimator,
    seq: u32,
    /// The question that waits for its answer, and when it was asked.
    asked: Option<(u32, i64)>,
    next: i64,
    /// Questions still to ask quickly.
    burst: u32,
    jumps: u32,
}

impl Default for Sync {
    fn default() -> Self {
        Self {
            estimator: ClockEstimator::new(WINDOW),
            seq: 0,
            asked: None,
            next: i64::MIN,
            burst: BURST,
            jumps: 0,
        }
    }
}

impl Sync {
    /// How long, in ns, until there is something to ask.
    pub fn wait(&self, now: i64) -> i64 {
        self.next.saturating_sub(now).clamp(0, INTERVAL_NS)
    }

    /// The next question, if it is time for one. Send it at once: it has the time in it.
    pub fn ask(&mut self, now: i64) -> Option<[u8; PACKET_LEN]> {
        if now < self.next {
            return None;
        }
        self.seq = self.seq.wrapping_add(1);
        self.asked = Some((self.seq, now));
        let interval = if self.burst > 0 {
            BURST_NS
        } else {
            INTERVAL_NS
        };
        self.burst = self.burst.saturating_sub(1);
        self.next = now.saturating_add(interval);
        Some(TimeSyncPacket::request(self.seq, now).encode())
    }

    /// What came back, and when. True if it was the answer.
    pub fn answer(&mut self, datagram: &[u8], now: i64) -> bool {
        let (Ok(p), Some((seq, t1))) = (TimeSyncPacket::decode(datagram), self.asked) else {
            return false;
        };
        if p.kind != PacketKind::Response || p.seq != seq || p.t1 != t1 {
            return false;
        }
        self.asked = None;
        if now.saturating_sub(t1) > TIMEOUT_NS {
            return false;
        }
        let sample = SyncSample {
            t1,
            t2: p.t2,
            t3: p.t3,
            t4: now,
        };
        let expected = self.estimator.offset_ns(now);
        let far = expected
            .is_some_and(|o| o.saturating_sub(sample.offset_ns()).saturating_abs() > JUMP_NS);
        if far {
            self.jumps += 1;
            if self.jumps < JUMPS {
                self.next = now;
                return false;
            }
            self.estimator.reset();
            (self.burst, self.next) = (BURST, now);
        }
        self.jumps = 0;
        self.estimator.add(sample)
    }

    /// The daemon's clock around `now`, once it is known.
    pub fn line(&self, now: i64) -> Option<Line> {
        if !self.estimator.is_synced() {
            return None;
        }
        Some(Line {
            at: now,
            offset: self.estimator.offset_ns(now)?,
            rate: (self.estimator.drift_ppm()? * 1_000.0) as i64,
        })
    }

    /// The fastest round trip of late, in ns.
    pub fn round_trip(&self) -> Option<i64> {
        self.estimator.min_delay_ns()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 1_000_000;

    fn reply(question: [u8; PACKET_LEN], t2: i64) -> [u8; PACKET_LEN] {
        let q = TimeSyncPacket::decode(&question).unwrap();
        TimeSyncPacket {
            kind: PacketKind::Response,
            t2,
            t3: t2,
            ..q
        }
        .encode()
    }

    /// Runs `s` for `seconds` against a daemon whose clock is `offset` ahead.
    fn run(s: &mut Sync, now: &mut i64, seconds: i64, offset: i64) {
        let end = *now + seconds * 1_000 * MS;
        while *now < end {
            if let Some(q) = s.ask(*now) {
                let answer = reply(q, *now + MS + offset);
                assert!(!s.answer(&q, *now + MS), "a question is no answer");
                s.answer(&answer, *now + 2 * MS);
            }
            *now += s.wait(*now).max(MS);
        }
    }

    fn offset(s: &Sync, now: i64) -> Option<i64> {
        s.line(now).map(|l| l.to_daemon(now) - now)
    }

    #[test]
    fn test_in_step_after_a_moment_and_again_after_a_restart() {
        let mut s = Sync::default();
        let mut now = 5_000 * MS;
        assert_eq!(s.line(now), None);
        run(&mut s, &mut now, 1, 777 * MS);
        assert_eq!(offset(&s, now), Some(777 * MS));
        assert_eq!(s.round_trip(), Some(2 * MS));
        // One answer off the mark changes nothing.
        now += 1_000 * MS;
        let q = s.ask(now).unwrap();
        assert!(!s.answer(&reply(q, 0), now + MS));
        assert_eq!(offset(&s, now), Some(777 * MS));
        // The daemon started again: its clock counts from zero.
        let zero = -now;
        run(&mut s, &mut now, 3, zero);
        assert_eq!(offset(&s, now), Some(zero));
    }

    #[test]
    fn test_a_line_follows_the_drift() {
        let line = Line {
            at: 1_000 * MS,
            offset: 5,
            rate: -50_000,
        };
        assert_eq!(line.to_daemon(1_000 * MS), 1_000 * MS + 5);
        assert_eq!(line.to_daemon(3_000 * MS), 3_000 * MS + 5 - 100_000);
        line.to_daemon(i64::MIN);
    }

    #[test]
    fn test_only_the_answer_in_time_counts() {
        let mut s = Sync::default();
        let q = s.ask(0).unwrap();
        assert!(s.ask(MS).is_none());
        assert!(!s.answer(b"", MS));
        assert!(!s.answer(&reply(q, 0), 600 * MS), "too slow");
        let old = reply(q, 0);
        s.ask(700 * MS).unwrap();
        assert!(!s.answer(&old, 701 * MS), "the answer to another question");
        assert_eq!(s.round_trip(), None);
    }
}
