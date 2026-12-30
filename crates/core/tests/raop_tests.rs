// SPDX-License-Identifier: Apache-2.0

//! AirPlay 1 audio: compressed Apple Lossless packets, as real senders make
//! them, taken out of the `.m4a` fixture.

use std::fs::File;

use audio_ninja::decode::FileDecoder;
use audio_ninja::receiver::raop::audio::PacketDecoder;
use audio_ninja::receiver::raop::sdp;
use symphonia::core::codecs::audio::well_known::CODEC_ID_ALAC;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::TrackType;
use symphonia::core::io::MediaSourceStream;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tone-alac.m4a");

/// The fixture's codec header, as the numbers an `fmtp` line holds, and its
/// packets.
fn packets() -> (String, Vec<Vec<u8>>) {
    let source = MediaSourceStream::new(Box::new(File::open(FIXTURE).unwrap()), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            Hint::new().with_extension("m4a"),
            source,
            Default::default(),
            Default::default(),
        )
        .unwrap();
    let track = format.default_track(TrackType::Audio).unwrap();
    let params = track.codec_params.as_ref().unwrap().audio().unwrap();
    assert_eq!(params.codec, CODEC_ID_ALAC);
    let h = params.extra_data.clone().unwrap();
    let u32_at = |i: usize| u32::from_be_bytes(h[i..i + 4].try_into().unwrap());
    let numbers = [
        u32_at(0),
        h[4].into(),
        h[5].into(),
        h[6].into(),
        h[7].into(),
        h[8].into(),
        h[9].into(),
        u16::from_be_bytes([h[10], h[11]]).into(),
        u32_at(12),
        u32_at(16),
        u32_at(20),
    ];
    let fmtp = numbers.map(|n: u32| n.to_string()).join(" ");
    let mut packets = Vec::new();
    while let Ok(Some(p)) = format.next_packet() {
        packets.push(p.data.into_vec());
    }
    (fmtp, packets)
}

#[test]
fn test_compressed_apple_lossless_decodes_bit_for_bit() {
    let (fmtp, packets) = packets();
    let sdp =
        format!("v=0\r\nm=audio 0 RTP/AVP 96\r\na=rtpmap:96 AppleLossless\r\na=fmtp:96 {fmtp}\r\n");
    let format = sdp::parse(sdp.as_bytes()).unwrap().format;
    assert_eq!((format.rate(), format.channels()), (44_100, 2));
    let mut decoder = PacketDecoder::new(format).unwrap();
    let mut left = Vec::new();
    for p in &packets {
        let out = decoder.decode(p).unwrap();
        left.extend(out.as_chunks::<2>().0.iter().map(|f| f[0]));
    }

    let mut file = FileDecoder::open(FIXTURE.as_ref()).unwrap();
    let mut expected = Vec::new();
    while let Some(b) = file.read_block(1024).unwrap() {
        expected.extend_from_slice(&b.channels[0]);
    }
    // The file says where its padding starts; packets do not.
    let n = expected.len().min(left.len());
    assert!(n > 20_000, "{n}");
    assert_eq!(left[..n], expected[..n]);
}

/// Whatever arrives must give an error or audio, never a panic or a hang.
#[test]
fn test_broken_packets_do_not_break_the_decoder() {
    let (fmtp, packets) = packets();
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for round in 0..60 {
        // The real settings, or odd ones that are let through.
        let settings = if round % 3 == 0 {
            fmtp.clone()
        } else {
            let depth = [16, 20, 24, 32][(next() % 4) as usize];
            format!(
                "{} 0 {depth} {} {} {} {} {} 0 0 44100",
                1 + next() % 4096,
                next() % 256,
                next() % 256,
                next() % 32,
                1 + next() % 2,
                next() % 65_536
            )
        };
        let sdp =
            format!("m=audio 0 RTP/AVP 96\na=rtpmap:96 AppleLossless\na=fmtp:96 {settings}\n");
        let format = sdp::parse(sdp.as_bytes()).unwrap().format;
        let mut decoder = PacketDecoder::new(format).unwrap();
        for _ in 0..60 {
            let mut p = packets[next() as usize % packets.len()].clone();
            match next() % 3 {
                0 => p.truncate(next() as usize % p.len()),
                1 => {
                    for _ in 0..1 + next() % 8 {
                        let i = next() as usize % p.len().min(64);
                        p[i] ^= 1 << (next() % 8);
                    }
                }
                _ => p = (0..next() % 600).map(|_| next() as u8).collect(),
            }
            if let Ok(out) = decoder.decode(&p) {
                assert!(out.len() <= 4096 * 2);
            }
        }
    }
}
