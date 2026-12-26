// SPDX-License-Identifier: Apache-2.0

//! Chunks waiting to be heard, and the unbroken audio they make.

use std::collections::VecDeque;
use std::sync::Arc;

use tracing::debug;

use super::chunks::{ChunkDecoder, StreamFormat};
use super::Event;

/// How long before it is heard audio goes to the engine: the 300 ms it
/// keeps queued, and about what a sound card adds.
pub const LEAD_NS: i64 = 350_000_000;
/// A gap up to this long is filled with silence. After a longer one, all
/// outputs start again together.
const MAX_GAP_NS: i64 = 300_000_000;
/// Times are whole microseconds, and servers follow their own source's
/// clock: smaller steps than this are not gaps.
const TOLERANCE_NS: i64 = 1_000_000;

struct Chunk {
    /// When its first frame is due, ns on the server's clock.
    at: i64,
    data: Vec<u8>,
    format: Arc<StreamFormat>,
}

/// The audio being handed over.
struct Running {
    rate: u32,
    channels: usize,
    /// The server's time of the frame after the last one.
    next: i64,
}

/// Keeps chunks as they came and decodes each when its time comes.
pub struct Schedule {
    queue: VecDeque<Chunk>,
    bytes: usize,
    max_bytes: usize,
    decoder: Option<(Arc<StreamFormat>, ChunkDecoder)>,
    running: Option<Running>,
    late: u64,
}

fn frames_to_ns(frames: usize, rate: u32) -> i64 {
    (frames as i128 * 1_000_000_000 / i128::from(rate)) as i64
}

fn ns_to_frames(ns: i64, rate: u32) -> usize {
    ((i128::from(ns.max(0)) * i128::from(rate) + 500_000_000) / 1_000_000_000) as usize
}

impl Schedule {
    /// Holding at most `max_bytes` of chunks.
    pub fn new(max_bytes: usize) -> Self {
        Self {
            queue: VecDeque::new(),
            bytes: 0,
            max_bytes,
            decoder: None,
            running: None,
            late: 0,
        }
    }

    /// Chunks that came after they should have been heard.
    pub fn late(&self) -> u64 {
        self.late
    }

    /// Queue a chunk due at `at` on the server's clock. False if there is
    /// no room for it.
    pub fn push(&mut self, at: i64, data: Vec<u8>, format: &Arc<StreamFormat>) -> bool {
        // Counted with what the entry itself takes, so empty ones add up.
        let size = data.len() + size_of::<Chunk>();
        if self.bytes + size > self.max_bytes {
            return false;
        }
        self.bytes += size;
        self.queue.push_back(Chunk {
            at,
            data,
            format: format.clone(),
        });
        true
    }

    /// Forget what is queued: the stream ended or jumped.
    pub fn clear(&mut self, out: &mut Vec<Event>) {
        self.queue.clear();
        self.bytes = 0;
        self.decoder = None;
        self.stop(out);
    }

    /// Forget what is queued from the server's time `from` on.
    pub fn clear_from(&mut self, from: i64) {
        self.queue.retain(|c| c.at < from);
        self.bytes = self
            .queue
            .iter()
            .map(|c| c.data.len() + size_of::<Chunk>())
            .sum();
    }

    fn stop(&mut self, out: &mut Vec<Event>) {
        if self.running.take().is_some() {
            out.push(Event::Stop);
        }
    }

    /// Hand over what is due at `now` on our clock. `heard_at` turns the
    /// server's time into ours, once it can.
    pub fn play_due(
        &mut self,
        now: i64,
        heard_at: impl Fn(i64) -> Option<i64>,
        out: &mut Vec<Event>,
    ) {
        while let Some(heard) = self.queue.front().and_then(|c| heard_at(c.at)) {
            if heard.saturating_sub(LEAD_NS) > now {
                break;
            }
            let Some(chunk) = self.queue.pop_front() else {
                break;
            };
            self.bytes -= chunk.data.len() + size_of::<Chunk>();
            self.play(&chunk, heard, now, out);
        }
        // Nothing has followed for a while, though nobody said so.
        if let Some(r) = &self.running {
            let dry = heard_at(r.next).map(|at| at.saturating_sub(LEAD_NS - MAX_GAP_NS));
            if dry.is_none_or(|at| at < now) {
                self.stop(out);
            }
        }
    }

    fn play(&mut self, chunk: &Chunk, heard: i64, now: i64, out: &mut Vec<Event>) {
        let (rate, channels) = (chunk.format.rate, chunk.format.channels);
        if self
            .decoder
            .as_ref()
            .is_none_or(|(f, _)| *f != chunk.format)
        {
            self.decoder = match ChunkDecoder::new((*chunk.format).clone()) {
                Ok(d) => Some((chunk.format.clone(), d)),
                Err(e) => {
                    debug!("a chunk is left out: {e}");
                    None
                }
            };
        }
        let Some((_, decoder)) = &mut self.decoder else {
            return;
        };
        let samples = match decoder.decode(&chunk.data) {
            Ok(s) => s,
            Err(e) => {
                debug!("a chunk did not decode: {e}");
                return;
            }
        };
        let frames = samples.len() / channels;
        let length = frames_to_ns(frames, rate);
        if frames == 0 {
            return;
        }
        if heard.saturating_add(length) <= now {
            self.late += 1;
            debug!("a chunk came too late ({} so far)", self.late);
            return;
        }

        let mut skip = 0;
        let gap = self
            .running
            .as_ref()
            .filter(|r| (r.rate, r.channels) == (rate, channels))
            .map(|r| chunk.at.saturating_sub(r.next))
            .filter(|gap| *gap <= MAX_GAP_NS);
        match gap {
            None => {
                if self.running.take().is_some() {
                    out.push(Event::Stop);
                }
                out.push(Event::Start { rate, channels });
            }
            // Kept, or everything after it would play early.
            Some(gap) if gap > TOLERANCE_NS => {
                out.push(Event::Frames(vec![0.0; ns_to_frames(gap, rate) * channels]));
            }
            // Already handed over (a server that changed its mind).
            Some(gap) if gap < -TOLERANCE_NS => {
                skip = ns_to_frames(gap.saturating_neg(), rate).min(frames);
            }
            Some(_) => {}
        }
        if skip == frames {
            return;
        }
        out.push(Event::Frames(samples[skip * channels..].to_vec()));
        self.running = Some(Running {
            rate,
            channels,
            next: chunk.at.saturating_add(length),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::chunks::{Codec, PcmLayout};
    use super::*;

    const MS: i64 = 1_000_000;
    /// The server's clock is this far ahead of ours.
    const AHEAD: i64 = 5_000 * MS;

    /// 8 frames a millisecond at 8 kHz, the lowest rate there is.
    fn mono(rate: u32) -> Arc<StreamFormat> {
        Arc::new(StreamFormat {
            codec: Codec::Pcm(PcmLayout::I16),
            rate,
            channels: 1,
        })
    }

    /// `ms` of the value `v`.
    fn data(ms: usize, v: i16) -> Vec<u8> {
        v.to_le_bytes().repeat(8 * ms)
    }

    fn due(s: &mut Schedule, now: i64) -> Vec<Event> {
        let mut out = Vec::new();
        s.play_due(now, |t| Some(t - AHEAD), &mut out);
        out
    }

    /// (value × 32768, frames) of each run of equal samples.
    fn runs(events: &[Event]) -> Vec<(i32, usize)> {
        let mut out: Vec<(i32, usize)> = Vec::new();
        for e in events {
            if let Event::Frames(f) = e {
                for v in f.iter().map(|x| (x * 32_768.0) as i32) {
                    match out.last_mut() {
                        Some((w, n)) if *w == v => *n += 1,
                        _ => out.push((v, 1)),
                    }
                }
            }
        }
        out
    }

    #[test]
    fn test_hands_over_a_lead_before_it_is_heard() {
        let (mut s, f) = (Schedule::new(1 << 20), mono(8000));
        for i in 0..3 {
            assert!(s.push(AHEAD + (1000 + i * 20) * MS, data(20, 1 + i as i16), &f));
        }
        assert_eq!(due(&mut s, 1000 * MS - LEAD_NS - 1), []);
        let e = due(&mut s, 1000 * MS - LEAD_NS);
        assert_eq!(
            e[0],
            Event::Start {
                rate: 8000,
                channels: 1
            }
        );
        assert_eq!(runs(&e), [(1, 160)]);
        assert_eq!(
            runs(&due(&mut s, 1040 * MS - LEAD_NS)),
            [(2, 160), (3, 160)]
        );
        assert_eq!(s.bytes, 0);
    }

    #[test]
    fn test_short_gap_is_silence_and_a_long_one_starts_again() {
        let (mut s, f) = (Schedule::new(1 << 20), mono(8000));
        s.push(AHEAD + 1000 * MS, data(20, 1), &f);
        s.push(AHEAD + 1050 * MS, data(20, 2), &f);
        s.push(AHEAD + 2000 * MS, data(20, 3), &f);
        let e = due(&mut s, 1050 * MS - LEAD_NS);
        assert_eq!(runs(&e), [(1, 160), (0, 240), (2, 160)]);
        // 300 ms after the last frame was handed over.
        assert_eq!(due(&mut s, 1370 * MS - LEAD_NS), []);
        assert_eq!(due(&mut s, 1371 * MS - LEAD_NS), [Event::Stop]);
        let e = due(&mut s, 2000 * MS - LEAD_NS);
        assert!(matches!(e[..], [Event::Start { .. }, Event::Frames(_)]));
    }

    #[test]
    fn test_rounded_times_are_not_gaps() {
        let (mut s, f) = (Schedule::new(1 << 20), mono(44_100));
        // 1024 frames at 44.1 kHz are 23.219954… ms.
        for i in 0..50i64 {
            let at = i * 1024 * 1_000_000_000 / 44_100 / 1000 * 1000;
            s.push(AHEAD + at, 7i16.to_le_bytes().repeat(1024), &f);
        }
        let e = due(&mut s, 1100 * MS - LEAD_NS);
        assert_eq!(runs(&e).len(), 1);
    }

    #[test]
    fn test_overlap_is_played_once() {
        let (mut s, f) = (Schedule::new(1 << 20), mono(8000));
        s.push(AHEAD + 1000 * MS, data(20, 1), &f);
        assert_eq!(runs(&due(&mut s, 1000 * MS - LEAD_NS)), [(1, 160)]);
        s.push(AHEAD + 1020 * MS, data(20, 2), &f);
        s.clear_from(AHEAD + 1020 * MS);
        // Sent again from 10 ms before what was already handed over ends.
        s.push(AHEAD + 1010 * MS, data(5, 3), &f);
        s.push(AHEAD + 1015 * MS, data(20, 4), &f);
        assert_eq!(runs(&due(&mut s, 1015 * MS - LEAD_NS)), [(4, 120)]);
    }

    #[test]
    fn test_late_audio_is_left_out() {
        let (mut s, f) = (Schedule::new(1 << 20), mono(8000));
        s.push(AHEAD + 1000 * MS, data(20, 1), &f);
        s.push(AHEAD + 1020 * MS, data(20, 2), &f);
        assert_eq!(runs(&due(&mut s, 1021 * MS)), [(2, 160)]);
        assert_eq!(s.late(), 1);
    }

    #[test]
    fn test_waits_for_the_servers_clock() {
        let (mut s, f) = (Schedule::new(1 << 20), mono(8000));
        s.push(AHEAD, data(20, 1), &f);
        let mut out = Vec::new();
        s.play_due(0, |_| None, &mut out);
        assert_eq!(out, []);
        assert_eq!(runs(&due(&mut s, 0)), [(1, 160)]);
    }

    #[test]
    fn test_new_rate_starts_again_and_clear_stops() {
        let mut s = Schedule::new(1 << 20);
        s.push(AHEAD + 1000 * MS, data(20, 1), &mono(8000));
        s.push(AHEAD + 1020 * MS, data(20, 1), &mono(16_000));
        let e = due(&mut s, 1020 * MS - LEAD_NS);
        assert!(matches!(
            e[..],
            [
                Event::Start { rate: 8000, .. },
                Event::Frames(_),
                Event::Stop,
                Event::Start { rate: 16_000, .. },
                Event::Frames(_)
            ]
        ));
        let mut out = Vec::new();
        s.clear(&mut out);
        s.clear(&mut out);
        assert_eq!(out, [Event::Stop], "once");
    }

    #[test]
    fn test_holds_so_much_and_no_more() {
        let (mut s, f) = (Schedule::new(1000), mono(8000));
        assert!(s.push(0, vec![0; 500], &f));
        assert!(!s.push(1, vec![0; 500], &f));
        let mut empty = 0;
        while s.push(2, Vec::new(), &f) {
            empty += 1;
        }
        assert!(empty < 20, "empty chunks count too");
    }
}
