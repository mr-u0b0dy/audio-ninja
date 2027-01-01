// SPDX-License-Identifier: Apache-2.0

//! Plays every frame when it is due.
//!
//! `audio_ninja::speaker::Playout` hands audio to an output that says later when it was heard. A board knows more: when
//! its hardware is done with a buffer, that buffer's next turn, to the microsecond. So here the output asks: this
//! buffer will be heard from then on, what goes in? [`Playout::fill`] looks up which frame of the stream is due at that
//! moment.
//!
//! What arrived waits in a ring of fixed size, each frame at the place its number gives it. Packets may come in any
//! order, and what never came is silence. Nothing is allocated while it plays.

use std::collections::VecDeque;

use audio_ninja_proto::speaker_proto::MediaPacket;

use crate::Frame;

/// Frames the ring holds: 341 ms at 48 kHz, 170 ms at 96 kHz. Audio comes 150 ms before it is due.
pub const RING_FRAMES: usize = 16_384;
/// A larger difference between when a frame is heard and when it is due is corrected at once.
pub const ALIGN_TOLERANCE_NS: i64 = 1_000_000;
/// A smaller one, once smoothed, is walked back one frame at a time.
pub const SLIP_TOLERANCE_NS: i64 = 200_000;
/// Weight of a new measurement in the smoothed difference.
const SMOOTHING: f32 = 0.05;
/// Buffers between two slipped frames. At 5 ms each that follows a clock that is 1000 ppm off; crystals are within 50.
const SLIP_EVERY: u32 = 4;
/// Frames in which the sound goes to silence and back where a packet is missing.
const FADE: i32 = 32;
/// Packets whose presentation time is remembered.
const MAX_ANCHORS: usize = 128;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub packets: u64,
    /// Packets that came after their audio was due.
    pub late_packets: u64,
    /// Frames that were due while the stream played and never came in time.
    pub lost_frames: u64,
    /// Times the timing was corrected at once after the stream had started.
    pub corrections: u64,
    /// Frames skipped (+) or repeated (-) to follow drift.
    pub slipped_frames: i64,
    /// Heard minus due for the latest buffer, in ns. Positive is late.
    pub error_ns: Option<i64>,
    /// The loudest sample since the last look.
    pub peak: u16,
    pub playing: bool,
}

pub struct Playout {
    rate: u32,
    ring: Vec<Frame>,
    /// One bit for each frame of the ring: it holds audio.
    have: Vec<u32>,
    /// The daemon's stream: SSRC and epoch. Another one starts from nothing.
    stream: Option<(u32, u16)>,
    /// Just after the newest frame that came, as a number that doesn't wrap. The ring is the frames before it.
    top: u64,
    /// Frame numbers and when they are due, on the daemon's clock. The oldest first.
    anchors: VecDeque<(u64, i64)>,
    /// The frame that is heard next.
    next: Option<u64>,
    smoothed: f32,
    since_slip: u32,
    /// 0 is silence, [`FADE`] is full.
    level: i32,
    last: Frame,
    stats: Stats,
}

impl Playout {
    /// For a stream at `rate`. Takes its memory now: 66 kB.
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate.max(1),
            ring: vec![[0; 2]; RING_FRAMES],
            have: vec![0; RING_FRAMES / 32],
            stream: None,
            top: 0,
            anchors: VecDeque::with_capacity(MAX_ANCHORS),
            next: None,
            smoothed: 0.0,
            since_slip: 0,
            level: 0,
            last: [0; 2],
            stats: Stats::default(),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The output runs at another rate from now on. What waited is dropped.
    pub fn set_rate(&mut self, rate: u32) {
        self.rate = rate.max(1);
        self.stream = None;
        self.clear();
    }

    /// What it did, and forget the peak.
    pub fn stats(&mut self) -> Stats {
        let stats = self.stats.clone();
        self.stats.peak = 0;
        stats
    }

    fn clear(&mut self) {
        self.have.fill(0);
        self.anchors.clear();
        self.next = None;
        self.smoothed = 0.0;
        self.stats.playing = false;
    }

    /// Take `audio`, which is the audio of `packet`: one channel, or left and right interleaved. Audio at another rate
    /// is ignored: [`Self::set_rate`] first.
    pub fn push(&mut self, packet: &MediaPacket, channels: usize, audio: &[i16]) {
        let frames = audio.len() / channels.max(1);
        if packet.sample_rate != self.rate || frames == 0 || frames > RING_FRAMES {
            return;
        }
        if self.stream != Some((packet.ssrc, packet.epoch)) {
            self.clear();
            self.stream = Some((packet.ssrc, packet.epoch));
            // Away from zero, so a packet from before the first one has a number too.
            self.top = (1 << 32) + u64::from(packet.timestamp);
        }
        self.stats.packets += 1;

        // The 32-bit number that is nearest to the newest one.
        let ahead = packet.timestamp.wrapping_sub(self.top as u32) as i32;
        let start = self.top.saturating_add_signed(ahead.into());
        let end = start + frames as u64;
        if end > self.top {
            // What lay there is from one round of the ring ago.
            self.mark(
                self.top.max(end.saturating_sub(RING_FRAMES as u64)),
                end,
                false,
            );
            self.top = end;
        }
        if start + RING_FRAMES as u64 <= self.top || self.next.is_some_and(|next| end <= next) {
            self.stats.late_packets += 1;
            return;
        }
        for (i, samples) in audio.chunks_exact(channels).enumerate() {
            let frame = [samples[0], samples[samples.len() - 1]];
            self.ring[(start + i as u64) as usize % RING_FRAMES] = frame;
        }
        self.mark(start, end, true);

        if self.anchors.len() == MAX_ANCHORS {
            self.anchors.pop_front();
        }
        let at = self.anchors.partition_point(|a| a.0 < start);
        if self.anchors.get(at).is_none_or(|a| a.0 != start) {
            self.anchors.insert(at, (start, packet.pts_ns));
        }
    }

    fn mark(&mut self, from: u64, to: u64, have: bool) {
        let mut at = from;
        while at < to {
            let place = at as usize % RING_FRAMES;
            let (word, bit) = (place / 32, place as u32 % 32);
            let n = (32 - bit).min((to - at).min(32) as u32);
            let bits = (u32::MAX >> (32 - n)) << bit;
            if have {
                self.have[word] |= bits;
            } else {
                self.have[word] &= !bits;
            }
            at += u64::from(n);
        }
    }

    fn frame(&self, at: u64) -> Option<Frame> {
        let place = at as usize % RING_FRAMES;
        let there = at < self.top
            && at + RING_FRAMES as u64 >= self.top
            && self.have[place / 32] >> (place % 32) & 1 == 1;
        there.then(|| self.ring[place])
    }

    fn frames_ns(&self, frames: i64) -> i64 {
        (i128::from(frames) * 1_000_000_000 / i128::from(self.rate)) as i64
    }

    /// The packet that says when frame `next` is due, or, before the stream plays, what is due at `at`.
    fn anchor(&self, at: i64) -> Option<(u64, i64)> {
        let past = match self.next {
            Some(next) => self.anchors.partition_point(|a| a.0 <= next),
            None => self.anchors.partition_point(|a| a.1 <= at),
        };
        self.anchors.get(past.saturating_sub(1)).copied()
    }

    /// Fill `out`, whose first frame is heard when the daemon's clock reads `at`; `None` while that isn't known.
    pub fn fill(&mut self, out: &mut [Frame], at: Option<i64>) {
        let (Some(at), true) = (at, !self.anchors.is_empty()) else {
            self.next = None;
            self.stats.playing = false;
            self.silence(out);
            return;
        };
        self.align(at);
        let mut next = self.next.unwrap_or_default();
        let was_playing = self.stats.playing;
        let (mut came, mut missing, mut peak) = (false, 0, self.stats.peak);
        for o in out.iter_mut() {
            let frame = self.frame(next);
            came |= frame.is_some();
            // After the newest packet the stream is over, or late. That isn't a loss yet.
            missing += u64::from(frame.is_none() && next < self.top);
            next += 1;
            *o = self.faded(frame);
            peak = peak.max(o[0].unsigned_abs()).max(o[1].unsigned_abs());
        }
        self.next = Some(next);
        self.stats.peak = peak;
        self.stats.playing = came || (was_playing && self.top > next);
        if was_playing {
            self.stats.lost_frames += missing;
        }
    }

    /// Choose the frame that is heard at `at`: go on, or go where the stream should be.
    fn align(&mut self, at: i64) {
        let Some((frame, due)) = self.anchor(at) else {
            return;
        };
        let wanted = |ns: i64| (i128::from(ns) * i128::from(self.rate)).div_euclid(1_000_000_000);
        let elapsed = at.saturating_sub(due);
        let Some(next) = self.next else {
            // Before the stream starts this is a frame that doesn't exist, which is silence.
            self.next = Some((i128::from(frame) + wanted(elapsed)).max(0) as u64);
            self.smoothed = 0.0;
            return;
        };
        let err = elapsed.saturating_sub(self.frames_ns(next as i64 - frame as i64));
        self.stats.error_ns = self.stats.playing.then_some(err);
        if err.saturating_abs() > ALIGN_TOLERANCE_NS {
            self.next = Some((i128::from(frame) + wanted(elapsed)).max(0) as u64);
            self.stats.corrections += u64::from(self.stats.playing);
            self.smoothed = 0.0;
            return;
        }
        self.smoothed += SMOOTHING * (err as f32 - self.smoothed);
        self.since_slip += 1;
        if self.smoothed.abs() > SLIP_TOLERANCE_NS as f32 && self.since_slip >= SLIP_EVERY {
            let step: i64 = if self.smoothed > 0.0 { 1 } else { -1 };
            self.next = Some(next.saturating_add_signed(step));
            self.smoothed -= (step * self.frames_ns(1)) as f32;
            self.since_slip = 0;
            if self.stats.playing {
                self.stats.slipped_frames += step;
            }
        }
    }

    fn silence(&mut self, out: &mut [Frame]) {
        for o in out {
            *o = self.faded(None);
        }
    }

    /// `frame`, or the way down to silence from the last one, and back up.
    fn faded(&mut self, frame: Option<Frame>) -> Frame {
        match frame {
            Some(frame) => {
                self.last = frame;
                self.level = (self.level + 1).min(FADE);
            }
            None => self.level = (self.level - 1).max(0),
        }
        if self.level == FADE {
            return self.last;
        }
        self.last.map(|x| (i32::from(x) * self.level / FADE) as i16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio_ninja_proto::speaker_proto::Payload;

    const RATE: u32 = 48_000;
    const MS: i64 = 1_000_000;
    /// 5 ms.
    const BUFFER: usize = 240;

    fn ns(frames: i64) -> i64 {
        frames * 1_000_000_000 / i64::from(RATE)
    }

    /// A packet whose samples say which frame they are, from `first` on. Frame 0 is due at 100 ms.
    fn packet(first: u32, frames: usize) -> MediaPacket {
        let sample = |i: usize| ((first as usize + i) % 30_000) as i16 + 1;
        MediaPacket {
            sequence: 0,
            timestamp: first,
            ssrc: 1,
            marker: false,
            pts_ns: 100 * MS + ns(first.into()),
            sample_rate: RATE,
            epoch: 0,
            payload: Payload::Pcm((0..frames).map(sample).collect()),
        }
    }

    fn push(p: &mut Playout, packet: &MediaPacket) {
        match &packet.payload {
            Payload::Pcm(s) => p.push(packet, 1, s),
            Payload::PcmStereo(s) => p.push(packet, 2, s),
            _ => unreachable!(),
        }
    }

    fn fill(p: &mut Playout, at: i64) -> Vec<Frame> {
        let mut out = vec![[0; 2]; BUFFER];
        p.fill(&mut out, Some(at));
        out
    }

    #[test]
    fn test_each_frame_is_heard_when_it_is_due() {
        let mut p = Playout::new(RATE);
        for i in [1, 0, 2, 3] {
            push(&mut p, &packet(i * 480, 480));
        }
        assert_eq!(fill(&mut p, 50 * MS), [[0; 2]; BUFFER], "not due yet");
        assert!(!p.stats().playing);
        // The stream starts in the middle of this buffer.
        let out = fill(&mut p, 100 * MS - ns(40));
        assert!(out[..40].iter().all(|f| *f == [0; 2]));
        assert!(out[40][0] >= 0 && out[39 + 32] == [32; 2], "{out:?}");
        assert_eq!(out[239], [200; 2], "both sides play the channel");
        let out = fill(&mut p, 100 * MS + ns(200));
        assert_eq!((out[0], out[239]), ([201; 2], [440; 2]));
        let s = p.stats();
        assert!(s.playing);
        assert_eq!((s.packets, s.late_packets, s.lost_frames), (4, 0, 0));
        assert_eq!((s.corrections, s.slipped_frames, s.peak), (0, 0, 440));
    }

    #[test]
    fn test_left_and_right() {
        let mut p = Playout::new(RATE);
        let samples = (0..480).map(|i| if i % 2 == 0 { 7 } else { -9 });
        let packet = MediaPacket {
            payload: Payload::PcmStereo(samples.collect()),
            ..packet(0, 1)
        };
        push(&mut p, &packet);
        assert_eq!(fill(&mut p, 100 * MS)[100], [7, -9]);
        assert_eq!(p.stats().peak, 9);
    }

    #[test]
    fn test_what_never_came_is_silence_without_a_click() {
        let mut p = Playout::new(RATE);
        let loud = |first| MediaPacket {
            payload: Payload::Pcm(vec![16_000; 480]),
            ..packet(first, 1)
        };
        push(&mut p, &loud(0));
        push(&mut p, &loud(960));
        let mut heard = Vec::new();
        for i in 0..6 {
            heard.extend(fill(&mut p, 100 * MS + ns(i * 240)));
        }
        assert_eq!(heard[479][0], 16_000);
        assert_eq!(heard[600][0], 0, "480 to 960 never came");
        assert_eq!(heard[1_000][0], 16_000);
        let step = heard.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).max();
        assert_eq!(step, Some(500));
        assert_eq!(p.stats().lost_frames, 480);

        // It turns up after all.
        push(&mut p, &loud(480));
        assert_eq!(p.stats().late_packets, 1);
        // The end of the stream isn't a loss.
        fill(&mut p, 130 * MS);
        fill(&mut p, 135 * MS);
        let s = p.stats();
        assert_eq!((s.lost_frames, s.playing), (480, false));
    }

    #[test]
    fn test_a_new_epoch_or_stream_drops_what_waited() {
        let mut p = Playout::new(RATE);
        push(&mut p, &packet(0, 480));
        fill(&mut p, 100 * MS);
        let seek = MediaPacket {
            epoch: 1,
            pts_ns: 200 * MS,
            ..packet(7_000, 480)
        };
        push(&mut p, &seek);
        assert_eq!(
            fill(&mut p, 105 * MS)[100],
            [0; 2],
            "the old stream is gone"
        );
        assert_eq!(fill(&mut p, 200 * MS)[100], [7_101; 2]);
        let other = MediaPacket {
            ssrc: 2,
            pts_ns: 300 * MS,
            ..packet(50, 480)
        };
        push(&mut p, &other);
        assert_eq!(fill(&mut p, 300 * MS)[100], [151; 2]);
        assert_eq!(p.stats().corrections, 0);
    }

    #[test]
    fn test_frame_numbers_wrap() {
        let mut p = Playout::new(RATE);
        let first = u32::MAX - 99;
        for i in 0..40u32 {
            let p2 = MediaPacket {
                pts_ns: 100 * MS + ns(i64::from(i) * 480),
                payload: Payload::Pcm(vec![i as i16 + 1; 480]),
                ..packet(first.wrapping_add(i * 480), 1)
            };
            push(&mut p, &p2);
            if i >= 2 {
                let at = 100 * MS + ns(i64::from(i - 2) * 480);
                assert_eq!(fill(&mut p, at)[100], [i as i16 - 1; 2]);
                fill(&mut p, at + ns(240));
            }
        }
        assert_eq!(p.stats().lost_frames, 0);
    }

    #[test]
    fn test_nothing_old_is_heard_again_after_a_round_of_the_ring() {
        let mut p = Playout::new(RATE);
        push(&mut p, &packet(0, 480));
        // Just a round later, and much later. Around them nothing came.
        for later in [RING_FRAMES as u32 + 100, 40 * RING_FRAMES as u32] {
            push(&mut p, &packet(later, 480));
            let at = 100 * MS + ns(i64::from(later));
            // What was heard last fades.
            assert_eq!(
                fill(&mut p, at - 10 * MS)[FADE as usize..],
                [[0; 2]; BUFFER - FADE as usize]
            );
            assert!(fill(&mut p, at)[100][0] > 0);
        }
        // Too old to have a place.
        push(&mut p, &packet(480, 480));
        assert_eq!(p.stats().late_packets, 1);
    }

    #[test]
    fn test_follows_a_clock_that_drifts() {
        for ppm in [-80.0, 80.0] {
            let mut p = Playout::new(RATE);
            let (mut sent, mut worst) = (0u32, 0);
            for i in 0..12_000i64 {
                // The board's buffers take longer, or less long, than they should.
                let at = 100 * MS + (i as f64 * 5e6 * (1.0 + ppm / 1e6)) as i64;
                while 100 * MS + ns(sent.into()) < at + 150 * MS {
                    push(&mut p, &packet(sent, 480));
                    sent += 480;
                }
                fill(&mut p, at);
                worst = worst.max(p.stats().error_ns.unwrap_or(0).abs());
            }
            let s = p.stats();
            // A minute: 80 ppm are 230 frames.
            let wanted = (60.0 * 48_000.0 * ppm / 1e6) as i64;
            assert!((s.slipped_frames - wanted).abs() < 20, "{s:?}");
            assert!(worst < 260_000, "{worst}");
            assert_eq!((s.corrections, s.lost_frames), (0, 0));
        }
    }

    #[test]
    fn test_a_jump_is_corrected_at_once() {
        let mut p = Playout::new(RATE);
        for i in 0..20 {
            push(&mut p, &packet(i * 480, 480));
        }
        fill(&mut p, 100 * MS);
        // The next buffer should have been heard at 105 ms.
        let out = fill(&mut p, 125 * MS);
        assert_eq!(out[100], [25 * 48 + 101; 2]);
        let s = p.stats();
        assert_eq!((s.corrections, s.error_ns), (1, Some(20 * MS)));
    }

    #[test]
    fn test_the_times_of_later_packets_count_when_they_play() {
        let mut p = Playout::new(RATE);
        push(&mut p, &packet(0, 480));
        // From here on everything is due 3 ms later.
        for i in 1..4 {
            let mut late = packet(i * 480, 480);
            late.pts_ns += 3 * MS;
            push(&mut p, &late);
        }
        assert_eq!(fill(&mut p, 100 * MS)[100], [101; 2]);
        assert_eq!(fill(&mut p, 105 * MS)[100], [341; 2], "not before its time");
        assert_eq!(p.stats().corrections, 0);
        assert_eq!(fill(&mut p, 113 * MS)[100], [581; 2]);
    }

    #[test]
    fn test_absurd_packets_do_no_harm() {
        let mut p = Playout::new(RATE);
        for (pts, timestamp) in [(i64::MIN, 0), (i64::MAX, 1 << 31), (0, u32::MAX)] {
            let odd = MediaPacket {
                pts_ns: pts,
                ..packet(timestamp, 480)
            };
            push(&mut p, &odd);
            for at in [i64::MIN, 0, i64::MAX] {
                fill(&mut p, at);
            }
        }
        let other_rate = MediaPacket {
            sample_rate: 44_100,
            ..packet(0, 480)
        };
        let before = p.stats().packets;
        push(&mut p, &other_rate);
        assert_eq!(p.stats().packets, before);
        p.set_rate(44_100);
        push(&mut p, &other_rate);
        assert_eq!(p.stats().packets, before + 1);
        p.fill(&mut [[0; 2]; 16], None);
        assert!(!p.stats().playing);
    }
}
