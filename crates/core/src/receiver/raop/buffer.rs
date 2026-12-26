// SPDX-License-Identifier: Apache-2.0

//! Puts audio packets back in order, finds the ones that are missing so
//! they can be asked for again, and gives each up when it is due.

use std::collections::BTreeMap;

/// Most packets waiting: about 8 s at 352 frames and 44.1 kHz. Senders
/// send about 2 s ahead.
const MAX_WAITING: u64 = 1024;
/// How long a gap may be a mere change of order, ms.
const REORDER_MS: i64 = 20;
/// How long the sender has to answer before it is asked again, ms.
const ASK_AGAIN_MS: i64 = 150;
/// Times a packet is asked for.
const MAX_ASKS: u8 = 4;
/// Most packets asked for at once.
const MAX_ASK_COUNT: u16 = 128;

struct Waiting {
    rtp_time: u32,
    payload: Vec<u8>,
}

struct Missing {
    /// When to ask for it, ms.
    ask_at: i64,
    asks: u8,
}

/// What comes out, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Packet {
        rtp_time: u32,
        payload: Vec<u8>,
    },
    /// It never came: play this much silence in its place.
    Lost {
        rtp_time: u32,
    },
}

/// The buffer. Sequence numbers are extended to 64 bits inside, so they do
/// not wrap.
pub struct PacketBuffer {
    waiting: BTreeMap<u64, Waiting>,
    missing: BTreeMap<u64, Missing>,
    /// The next to come out, once the first has arrived.
    next: Option<u64>,
    /// One past the newest that has arrived.
    end: u64,
    /// Packets before this one belong to what was flushed.
    floor: Option<u16>,
    /// Frames in a packet, to tell when a missing one is due.
    frames: u32,
}

impl PacketBuffer {
    pub fn new(frames: u32) -> Self {
        Self {
            waiting: BTreeMap::new(),
            missing: BTreeMap::new(),
            next: None,
            end: 0,
            floor: None,
            frames,
        }
    }

    /// Frames in each packet, when a decoded one shows it.
    pub fn set_frames(&mut self, frames: u32) {
        self.frames = frames.max(1);
    }

    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// Forget everything. The next packet starts anew, unless it is older
    /// than `first`.
    pub fn flush(&mut self, first: Option<u16>) {
        self.waiting.clear();
        self.missing.clear();
        self.next = None;
        self.floor = first;
    }

    /// Whether anything waits to come out.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Take in a packet. False if it was of no use: too late, there
    /// already, or from before a flush.
    pub fn insert(&mut self, seq: u16, rtp_time: u32, payload: &[u8], now_ms: i64) -> bool {
        let Some(next) = self.next else {
            if let Some(floor) = self.floor.take() {
                if (seq.wrapping_sub(floor) as i16) < 0 {
                    self.floor = Some(floor);
                    return false;
                }
            }
            // Far from 0, so earlier ones can still be told apart.
            let first = (1 << 32) + u64::from(seq);
            self.next = Some(first);
            self.end = first;
            return self.put(first, rtp_time, payload, now_ms);
        };
        let ahead = seq.wrapping_sub(self.end as u16) as i16;
        let at = self.end.wrapping_add_signed(i64::from(ahead));
        if at >= next + MAX_WAITING {
            // The sender jumped, or nothing was taken out for long.
            self.flush(None);
            return self.insert(seq, rtp_time, payload, now_ms);
        }
        if at < next || self.waiting.contains_key(&at) {
            return false;
        }
        self.put(at, rtp_time, payload, now_ms)
    }

    fn put(&mut self, at: u64, rtp_time: u32, payload: &[u8], now_ms: i64) -> bool {
        self.missing.remove(&at);
        for gap in self.end..at {
            self.missing.insert(
                gap,
                Missing {
                    ask_at: now_ms + REORDER_MS,
                    asks: 0,
                },
            );
        }
        self.end = self.end.max(at + 1);
        self.waiting.insert(
            at,
            Waiting {
                rtp_time,
                payload: payload.to_vec(),
            },
        );
        true
    }

    /// The next packet, if `due` says its time has come. A missing one is
    /// given up when it would have been due and a later one has arrived.
    pub fn pop(&mut self, due: impl Fn(u32) -> bool) -> Option<Item> {
        let next = self.next?;
        let (&at, first) = self.waiting.first_key_value()?;
        let gap = (at - next) as u32;
        let rtp_time = first.rtp_time.wrapping_sub(gap.wrapping_mul(self.frames));
        if !due(rtp_time) {
            return None;
        }
        self.next = Some(next + 1);
        if gap > 0 {
            self.missing.remove(&next);
            return Some(Item::Lost { rtp_time });
        }
        let w = self.waiting.pop_first()?.1;
        Some(Item::Packet {
            rtp_time,
            payload: w.payload,
        })
    }

    /// A run of missing packets to ask for now: the first and how many.
    pub fn ask(&mut self, now_ms: i64) -> Option<(u16, u16)> {
        let mut run: Option<(u64, u16)> = None;
        for (&at, m) in &mut self.missing {
            let wanted = m.asks < MAX_ASKS && now_ms >= m.ask_at;
            match &mut run {
                None if wanted => run = Some((at, 1)),
                None => continue,
                Some((first, count))
                    if wanted && at == *first + u64::from(*count) && *count < MAX_ASK_COUNT =>
                {
                    *count += 1;
                }
                Some(_) => break,
            }
            m.asks += 1;
            m.ask_at = now_ms + ASK_AGAIN_MS;
        }
        run.map(|(first, count)| (first as u16, count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: u32 = 352;

    fn buffer() -> PacketBuffer {
        PacketBuffer::new(F)
    }

    fn put(b: &mut PacketBuffer, seq: u16, now: i64) -> bool {
        b.insert(seq, u32::from(seq).wrapping_mul(F), &seq.to_be_bytes(), now)
    }

    /// The sequence numbers that come out; `None` for a lost one.
    fn drain(b: &mut PacketBuffer) -> Vec<Option<u16>> {
        std::iter::from_fn(|| b.pop(|_| true))
            .map(|i| match i {
                Item::Packet { payload, .. } => {
                    Some(u16::from_be_bytes(payload.try_into().unwrap()))
                }
                Item::Lost { .. } => None,
            })
            .collect()
    }

    #[test]
    fn test_order_is_restored_across_the_wrap() {
        let mut b = buffer();
        for s in [65_534, 0, 65_535, 1, 1, 65_535] {
            put(&mut b, s, 0);
        }
        assert_eq!(
            drain(&mut b),
            [Some(65_534), Some(65_535), Some(0), Some(1)]
        );
        assert!(!put(&mut b, 0, 0), "it has been played");
        assert!(put(&mut b, 2, 0));
    }

    #[test]
    fn test_comes_out_when_due() {
        let mut b = buffer();
        put(&mut b, 10, 0);
        put(&mut b, 12, 0);
        let due = |t: u32| move |x: u32| x <= t * F;
        assert_eq!(b.pop(due(9)), None);
        assert!(matches!(b.pop(due(10)), Some(Item::Packet { .. })));
        assert_eq!(b.pop(due(10)), None, "11 may still come");
        assert_eq!(b.pop(due(11)), Some(Item::Lost { rtp_time: 11 * F }));
        assert!(!put(&mut b, 11, 0), "too late now");
        assert!(matches!(b.pop(due(12)), Some(Item::Packet { .. })));
        assert_eq!(b.pop(|_| true), None);
    }

    #[test]
    fn test_missing_packets_are_asked_for() {
        let mut b = buffer();
        put(&mut b, 65_533, 0);
        put(&mut b, 2, 0);
        put(&mut b, 5, 0);
        assert_eq!(b.ask(10), None, "may only be out of order");
        assert_eq!(b.ask(20), Some((65_534, 4)));
        assert_eq!(b.ask(20), Some((3, 2)));
        assert_eq!(b.ask(20), None);
        // One arrives; the rest is asked for again, but not for ever.
        put(&mut b, 65_534, 30);
        assert_eq!(b.ask(170), Some((65_535, 3)));
        let mut asks = 0;
        for t in 0..100 {
            while b.ask(200 + t * 50).is_some() {
                asks += 1;
            }
        }
        assert!((3..12).contains(&asks), "{asks}");
        for s in [65_535, 0, 1, 3, 4] {
            assert!(put(&mut b, s, 40), "{s}");
        }
        assert_eq!(b.ask(10_000), None);
        assert!(drain(&mut b).iter().all(Option::is_some));
    }

    #[test]
    fn test_flush_drops_what_is_older() {
        let mut b = buffer();
        put(&mut b, 100, 0);
        b.flush(Some(200));
        assert!(b.is_empty());
        assert!(!put(&mut b, 199, 0), "still on its way when flushed");
        assert!(put(&mut b, 200, 0));
        assert_eq!(drain(&mut b), [Some(200)]);
    }

    #[test]
    fn test_a_jump_starts_over() {
        let mut b = buffer();
        put(&mut b, 1, 0);
        put(&mut b, 5_000, 0);
        assert_eq!(drain(&mut b), [Some(5_000)]);
        for s in 0..60_000u32 {
            put(&mut b, s as u16, 0);
            assert!(b.waiting.len() <= MAX_WAITING as usize);
            assert!(b.missing.len() <= MAX_WAITING as usize);
        }
    }
}
