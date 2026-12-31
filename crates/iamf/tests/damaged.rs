// SPDX-License-Identifier: Apache-2.0

//! Damaged streams are refused, and nothing is written past the end of a buffer.
//! (libiamf 2.0.1 as published doesn't check these; see `crates/iamf-sys/patches`.)

use audio_ninja_iamf::{decode_all, DecoderConfig};

#[path = "common/iamf_writer.rs"]
mod w;

/// Four seconds of stereo whose descriptors say `samples_per_frame`, whatever its frames hold.
fn claims(samples_per_frame: &[u8]) -> Vec<u8> {
    let bed = w::Element {
        id: 1,
        kind: w::Kind::Bed {
            layout: w::STEREO,
            coupled: 1,
        },
        channels: vec![vec![0.25; 4 * w::RATE as usize]; 2],
    };
    let mix = w::Mix {
        id: 1,
        label: None,
        elements: vec![1],
        loudness: vec![w::Measured::Speakers(0, -20.0)],
    };
    let mut bytes = w::write(&[bed], &[mix]);
    // The codec OBU: type, size, ID, "ipcm", then the samples per frame as LEB128 (960).
    let at = bytes.windows(4).position(|s| s == b"ipcm").unwrap() + 4;
    assert_eq!(bytes[at..at + 2], [0xc0, 0x07]);
    bytes[at - 6] += samples_per_frame.len() as u8 - 2;
    bytes.splice(at..at + 2, samples_per_frame.iter().copied());
    bytes
}

fn decodes(stream: &[u8]) -> bool {
    decode_all::<i16>(stream, &DecoderConfig::default()).is_ok_and(|d| !d.samples.is_empty())
}

#[test]
fn a_frame_longer_than_announced_is_refused() {
    assert!(decodes(&claims(&[0xc0, 0x07])), "960, as written");
    assert!(!decodes(&claims(&[0x90, 0x00])), "16");
}

#[test]
fn an_impossible_frame_size_is_refused() {
    // 2^31 samples, times two channels, is nothing in 32 bits.
    assert!(!decodes(&claims(&[0x80, 0x80, 0x80, 0x80, 0x08])));
    // More than any codec has, but few enough to count.
    assert!(!decodes(&claims(&[0x80, 0x80, 0x80, 0x01])));
}

#[test]
fn more_streams_than_there_is_room_for_are_refused() {
    let object = |streams| {
        let element = w::Element {
            id: 1,
            kind: w::Kind::Object {
                azimuth: 0,
                elevation: 0,
            },
            channels: vec![vec![0.25; w::FRAME]; streams],
        };
        let mix = w::Mix {
            id: 1,
            label: None,
            elements: vec![1],
            loudness: vec![w::Measured::Speakers(0, -20.0)],
        };
        w::write(&[element], &[mix])
    };
    assert!(decodes(&object(1)));
    assert!(!decodes(&object(60)));
}

/// A frame of FLAC, stereo with 16 bits, that stores `left` and `right` as they are.
fn flac_frame(left: &[i16], right: &[i16]) -> Vec<u8> {
    let crc = |data: &[u8], bits: u32, poly: u32| {
        data.iter().fold(0u32, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte) << (bits - 8), |c, _| {
                (c << 1 ^ if c >> (bits - 1) & 1 == 1 { poly } else { 0 }) & ((1 << bits) - 1)
            })
        })
    };
    // Block size below, sample rate of the stream, two channels, 16 bits, frame 0.
    let mut frame = vec![0xff, 0xf8, 0x70, 0x18, 0];
    frame.extend((left.len() as u16 - 1).to_be_bytes());
    frame.push(crc(&frame, 8, 0x07) as u8);
    for channel in [left, right] {
        frame.push(1 << 1); // as they are
        frame.extend(channel.iter().flat_map(|s| s.to_be_bytes()));
    }
    let sum = crc(&frame, 16, 0x8005) as u16;
    frame.extend(sum.to_be_bytes());
    frame
}

/// libFLAC takes 8 KB at a time, and libiamf used to give it all of a frame.
#[test]
fn a_flac_frame_of_more_than_8_kb_plays() {
    const FRAME: usize = 4096;
    let ramp: Vec<i16> = (0..FRAME as i16).collect();
    let down: Vec<i16> = ramp.iter().map(|s| -s).collect();

    let mut info = vec![0x80, 0, 0, 34]; // the only block: STREAMINFO
    info.extend((FRAME as u16).to_be_bytes());
    info.extend((FRAME as u16).to_be_bytes());
    info.extend([0; 6]); // frame sizes unknown
    info.extend(((w::RATE << 12) | (1 << 9) | (15 << 4)).to_be_bytes()); // stereo, 16 bits
    info.extend([0; 4 + 16]); // length and MD5 unknown

    let mut codec = vec![0];
    codec.extend(b"fLaC");
    codec.extend([0x80, 0x20]); // 4096 samples per frame
    codec.extend([0, 0]);
    codec.extend(&info);

    // The descriptors of an LPCM stream, with the codec and the frames replaced.
    let mut stream = claims(&[0xc0, 0x07]);
    let at = stream.windows(4).position(|s| s == b"ipcm").unwrap() - 3;
    let old = 2 + usize::from(stream[at + 1]);
    let new: Vec<u8> = [0, codec.len() as u8].into_iter().chain(codec).collect();
    stream.splice(at..at + old, new);
    let mut end = 0;
    while stream[end] >> 3 != 6 {
        end += 2 + usize::from(stream[end + 1]);
    }
    stream.truncate(end);
    let frame = flac_frame(&ramp, &down);
    assert!(frame.len() > 2 * 8192);
    for _ in 0..3 {
        stream.extend([
            6 << 3,
            frame.len() as u8 | 0x80,
            (frame.len() >> 7) as u8 | 0x80,
            (frame.len() >> 14) as u8,
        ]);
        stream.extend(&frame);
    }

    let config = DecoderConfig {
        peak_limiter_db: None,
        ..DecoderConfig::default()
    };
    let decoded = decode_all::<i16>(&stream, &config).expect("decode").samples;
    assert_eq!(decoded.len(), 3 * 2 * FRAME);
    for (i, s) in decoded.chunks(2).enumerate() {
        let x = (i % FRAME) as i16;
        assert_eq!(s, [x, -x], "sample {i}");
    }
}

/// Bytes changed, lost and added at random (the same ones each time), mostly where the stream is
/// described. What comes out doesn't matter, only that something does.
#[test]
fn damaged_files_are_an_error_or_play() {
    let files = [
        &include_bytes!("data/test_000003.iamf")[..9000],
        include_bytes!("data/test_000032.iamf"),
        &include_bytes!("data/test_000072.iamf")[..9000],
        include_bytes!("data/test_000116.iamf"),
    ];
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as usize % n
    };
    for _ in 0..500 {
        let mut stream = files[below(files.len())].to_vec();
        for _ in 0..=below(5) {
            let described = below(4) > 0;
            let at = below(if described { 200 } else { stream.len() });
            match below(4) {
                0 | 1 => stream[at] = below(256) as u8,
                2 => drop(stream.remove(at)),
                _ => stream.insert(at, below(256) as u8),
            }
        }
        decodes(&stream);
    }
}
