// SPDX-License-Identifier: Apache-2.0

//! The parsers that read bytes from the network must return errors, never
//! panic, whatever arrives: random bytes, truncations and bit flips of
//! valid messages. Seeded, so a failure reproduces.

use audio_ninja::clock::{ClockEstimator, SyncSample};
use audio_ninja::ptp::Message as PtpMessage;
use audio_ninja::sink::sendspin::proto as sendspin;
use audio_ninja::sink::snapcast::proto as snapcast;
use audio_ninja::speaker_proto::{decode_control, MediaPacket};
use audio_ninja::timesync::TimeSyncPacket;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, max: usize) -> Vec<u8> {
        let n = (self.next() % (max as u64 + 1)) as usize;
        (0..n).map(|_| self.next() as u8).collect()
    }

    /// A valid message, truncated, with a few bits flipped, or extended.
    fn mutate(&mut self, valid: &[u8]) -> Vec<u8> {
        let mut v = valid.to_vec();
        match self.next() % 3 {
            0 => v.truncate((self.next() % (v.len() as u64 + 1)) as usize),
            1 => {
                for _ in 0..1 + self.next() % 4 {
                    if !v.is_empty() {
                        let i = (self.next() % v.len() as u64) as usize;
                        v[i] ^= 1 << (self.next() % 8);
                    }
                }
            }
            _ => {
                let extra = self.bytes(16);
                v.extend(extra);
            }
        }
        v
    }
}

/// Fewer in debug builds (CI), which run about ten times slower.
const ROUNDS: usize = if cfg!(debug_assertions) {
    50_000
} else {
    200_000
};

fn run(name: &str, valid: &[Vec<u8>], max: usize, mut parse: impl FnMut(&[u8])) {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for round in 0..ROUNDS {
        let input = if valid.is_empty() || round % 2 == 0 {
            rng.bytes(max)
        } else {
            let v = &valid[round % valid.len()];
            rng.mutate(v)
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse(&input)));
        assert!(result.is_ok(), "{name} panicked on {input:02x?}");
    }
}

#[test]
fn test_ptp_decode_never_panics() {
    // Well-formed headers of every message type and length.
    let mut valid = Vec::new();
    for len in [44usize, 54, 64] {
        for ty in [0u8, 1, 8, 9, 0xB] {
            let mut b = vec![0u8; len];
            b[0] = ty;
            b[1] = 2;
            b[2..4].copy_from_slice(&(len as u16).to_be_bytes());
            if PtpMessage::decode(&b).is_ok() {
                valid.push(b);
            }
        }
    }
    assert!(!valid.is_empty());
    run("ptp", &valid, 128, |b| {
        if let Ok(m) = PtpMessage::decode(b) {
            // Whatever decodes must encode again.
            let _ = m.encode();
        }
    });
}

#[test]
fn test_timesync_decode_never_panics() {
    run("timesync", &[], 96, |b| {
        let _ = TimeSyncPacket::decode(b);
    });
}

#[test]
fn test_speaker_protocol_never_panics() {
    run("speaker control", &[], 256, |b| {
        let _ = decode_control(b);
    });
    run("speaker media", &[], 1500, |b| {
        let _ = MediaPacket::decode(b);
    });
}

#[test]
fn test_snapcast_parsers_never_panic() {
    run("snapcast", &[], 256, |b| {
        let _ = snapcast::parse_codec_header(b);
        let _ = snapcast::parse_wire_chunk(b);
        let _ = snapcast::parse_time(b);
        if let Ok(base) = <&[u8; snapcast::BASE_LEN]>::try_from(b) {
            let _ = snapcast::Base::decode(base);
        }
    });
}

#[test]
fn test_sendspin_parsers_never_panic() {
    run("sendspin init", &[], 512, |b| {
        let _ = sendspin::parse_client_init(b);
    });
    // Envelopes: type byte, then payload, reassembled up to a limit.
    let valid: Vec<Vec<u8>> = vec![vec![0, b'{', b'}'], vec![1, 0, 0, 0, 1, 2], vec![4]];
    let mut r = sendspin::Reassembler::new(4096);
    run("sendspin reassembler", &valid, 600, |b| {
        if r.push(b).is_err() {
            r = sendspin::Reassembler::new(4096);
        }
    });
}

/// Values from the wire reach stateful code, not only the decoders: a
/// time-sync reply's t2/t3 go straight into the clock estimator.
#[test]
fn test_clock_estimator_takes_any_sample() {
    let mut rng = Rng(0x5eed_c10c);
    let edge = [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX - 1, i64::MAX];
    let pick = |rng: &mut Rng| match rng.next() % 3 {
        0 => edge[(rng.next() % edge.len() as u64) as usize],
        1 => rng.next() as i64,
        _ => (rng.next() % 10_000_000_000) as i64,
    };
    for _ in 0..ROUNDS / 10 {
        let mut est = ClockEstimator::new(16);
        for _ in 0..8 {
            let s = SyncSample {
                t1: pick(&mut rng),
                t2: pick(&mut rng),
                t3: pick(&mut rng),
                t4: pick(&mut rng),
            };
            let _ = (s.offset_ns(), s.delay_ns(), s.local_mid_ns());
            est.add(s);
            let t = pick(&mut rng);
            let _ = (est.to_remote(t), est.to_local(t));
        }
    }
}
