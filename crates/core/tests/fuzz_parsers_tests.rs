// SPDX-License-Identifier: Apache-2.0

//! The parsers that read bytes from the network must return errors, never
//! panic, whatever arrives: random bytes, truncations and bit flips of
//! valid messages. Seeded, so a failure reproduces.

use audio_ninja::clock::{ClockEstimator, SyncSample};
use audio_ninja::hrtf::Ears;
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

/// Everything an AirPlay sender can send, through the state it reaches.
#[test]
fn test_airplay_parsers_never_panic() {
    use audio_ninja::receiver::raop::buffer::PacketBuffer;
    use audio_ninja::receiver::raop::packets::{self, sender, Control, Sync};
    use audio_ninja::receiver::raop::timeline::Timeline;
    use audio_ninja::receiver::raop::{dmap, rtsp, sdp};

    let sdp_text = b"v=0\r\ni=x\r\nm=audio 0 RTP/AVP 96\r\na=rtpmap:96 AppleLossless\r\n\
        a=fmtp:96 352 0 16 40 10 14 2 255 0 0 44100\r\n";
    run("airplay sdp", &[sdp_text.to_vec()], 300, |b| {
        let _ = sdp::parse(b);
    });
    let mut request = b"SETUP rtsp://a/1 RTSP/1.0\r\nCSeq: 1\r\nRTP-Info: seq=1;rtptime=2\r\n\
        Transport: RTP/AVP/UDP;control_port=1;timing_port=2\r\nContent-Length: 9\r\n\r\n"
        .to_vec();
    request.extend(b"volume: 1");
    run("airplay rtsp", &[request], 400, |b| {
        if let Ok(Some((r, used))) = rtsp::parse(b) {
            assert!(used <= b.len());
            let _ = (r.rtp_info(), r.content_type(), rtsp::parameters(&r.body));
            let _ = r.header("Transport").and_then(rtsp::parse_transport);
        }
    });
    let track = dmap::item(b"mlit", &dmap::item(b"minm", b"Song"));
    run("airplay dmap", &[track], 200, |b| {
        let _ = dmap::read_track(b);
    });

    let sync = Sync {
        heard: 1,
        ntp: 2 << 32,
        next: 3,
    };
    let audio = sender::audio(1, 352, true, &[1; 8]);
    let valid = [
        audio.clone(),
        sender::resent(&audio),
        sender::sync(sync, false),
        sender::timing_reply(&packets::timing_request(5), 6).unwrap(),
    ];
    let mut buffer = PacketBuffer::new(352);
    let mut timeline = Timeline::new(44_100);
    let mut now = 0i64;
    run("airplay packets", &valid, 64, |b| {
        now += 1_000_000;
        let audio = match packets::parse_control(b) {
            Some(Control::Resent(a)) => Some(a),
            Some(Control::Sync(s)) => {
                timeline.on_sync(&s, now);
                None
            }
            None => packets::parse_audio(b),
        };
        if let Some(a) = audio {
            buffer.insert(a.seq, a.rtp_time, a.payload, now / 1_000_000);
            timeline.on_audio(a.rtp_time, now);
        }
        timeline.request(now);
        if let Some(r) = packets::parse_timing(b) {
            timeline.on_reply(&r, now);
        }
        let _ = buffer.ask(now / 1_000_000);
        let _ = buffer.pop(|t| timeline.heard_at(t).is_some_and(|at| at <= now));
    });
}

/// Everything a Snapcast server can send a client, and a Sendspin server a
/// player.
#[test]
fn test_synced_player_parsers_never_panic() {
    use audio_ninja::receiver::synced::chunks::{flac_header, ChunkDecoder, Codec, StreamFormat};
    use audio_ninja::receiver::{sendspin, snapcast};
    use audio_ninja::sink::snapcast::proto;

    let settings = proto::server_settings(1000, 0, 50, false);
    let samples: Vec<i32> = (0..256).map(|i| i * 90).collect();
    let mut flac = audio_ninja::flac::FlacEncoder::new(48_000, 1, 16);
    let header = flac.header(16, 4096);
    let frame = flac.encode_frame(&samples);
    let mut streams = Vec::new();
    for (codec, data) in [
        (proto::pcm_codec_header(48_000, 16, 2), vec![1; 64]),
        (proto::codec_header("flac", &header), frame.clone()),
        (proto::opus_codec_header(48_000, 16, 2), vec![0xfc; 20]),
    ] {
        let mut b = proto::message(proto::SERVER_SETTINGS, 0, &settings);
        b.extend(proto::time_reply(1, 5, 7));
        b.extend(proto::message(proto::CODEC_HEADER, 0, &codec));
        b.extend(proto::wire_chunk_message(1_000_000, &data));
        b.extend(proto::wire_chunk_message(3_000_000, &data));
        streams.push(b);
    }
    run("snapcast client", &streams, 400, snapcast::fuzz);

    let info = flac_header(&header).unwrap();
    let mut decoders = [Codec::Flac(info.header), Codec::Opus].map(|codec| {
        let format = StreamFormat {
            codec,
            rate: 48_000,
            channels: 1,
        };
        ChunkDecoder::new(format).unwrap()
    });
    run("synced chunks", &[frame], 400, |b| {
        for d in &mut decoders {
            let _ = d.decode(b);
        }
    });

    let messages = [
        r#"{"codec":"flac","sample_rate":48000,"channels":2,"bit_depth":16,"codec_header":"ZkxhQw=="}"#,
        r#"{"timestamp":1,"title":"x","progress":{"track_duration":1},"roles":["player"]}"#,
    ];
    let messages = messages.map(|m| m.as_bytes().to_vec());
    run("sendspin player", &messages, 200, sendspin::fuzz);
}

/// SOFA files, which people download: whole ones with a few bytes changed,
/// most of them where the file says what is where.
#[test]
fn test_sofa_files_never_panic() {
    let valid: Vec<Vec<u8>> = ["netcdf", "old-group", "newest"]
        .iter()
        .map(|name| {
            let dir = env!("CARGO_MANIFEST_DIR");
            std::fs::read(format!("{dir}/tests/fixtures/sofa/{name}.sofa")).unwrap()
        })
        .collect();
    let rounds = if cfg!(debug_assertions) { 600 } else { 20_000 };
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..rounds {
        let mut file = valid[round % valid.len()].clone();
        for _ in 0..1 + rng.next() % 6 {
            let n = file.len() as u64;
            // Addresses and sizes stand in a few places, close together.
            let within = [512, 4096, 16_384, n][(rng.next() % 4) as usize].min(n);
            let from = [0, n - within][(rng.next() % 2) as usize];
            let at = (from + rng.next() % within) as usize;
            file[at] = match rng.next() % 4 {
                0 => 0,
                1 => 0xff,
                2 => file[at] ^ (1 << (rng.next() % 8)),
                _ => rng.next() as u8,
            };
        }
        let result = std::panic::catch_unwind(|| Ears::from_sofa(&file).map(|e| e.to_bytes()));
        assert!(result.is_ok(), "round {round} panicked");
        if let Ok(Ok(ears)) = result {
            assert!(Ears::from_bytes(&ears).is_some(), "round {round}");
        }
    }
}
