// SPDX-License-Identifier: Apache-2.0

//! The FLAC encoder against an independent decoder (symphonia): streams of
//! mono and stereo, 16- and 24-bit, with blocks of different sizes, decode
//! back to exactly the input.

use std::io::Cursor;

use audio_ninja::flac::{FlacEncoder, MIN_BLOCK};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Decode a whole FLAC stream to interleaved i32 (at the stream's depth).
fn decode(bytes: Vec<u8>, bits: u32) -> Vec<i32> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("flac");
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .expect("probe");
    let track = format.default_track(TrackType::Audio).expect("track");
    let params = track.codec_params.as_ref().unwrap().audio().unwrap();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default().verify(true))
        .expect("decoder");
    let mut out = Vec::new();
    let mut samples = Vec::<i32>::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => panic!("packet: {e}"),
        };
        let decoded = decoder.decode(&packet).expect("decode");
        decoded.copy_to_vec_interleaved(&mut samples);
        // symphonia scales to the full i32 range.
        out.extend(samples.iter().map(|&s| s >> (32 - bits)));
    }
    out
}

fn signal(frames: usize, channels: usize, bits: u32, seed: u64) -> Vec<i32> {
    let max = ((1i64 << (bits - 1)) - 1) as f64;
    let mut x = seed;
    let mut noise = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % 2001) as f64 / 1000.0 - 1.0
    };
    (0..frames)
        .flat_map(|i| {
            let t = i as f64 / 48_000.0;
            (0..channels)
                .map(|c| {
                    let tone = (2.0 * std::f64::consts::PI * (440.0 + 110.0 * c as f64) * t).sin();
                    let s = 0.6 * tone + 0.05 * noise();
                    // A full-scale step now and then exercises big residuals.
                    let s = if i % 5000 == 4999 { -1.0 } else { s };
                    (s * max).round() as i32
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn round_trip(channels: usize, bits: u32, blocks: &[usize]) {
    let total: usize = blocks.iter().sum();
    let input = signal(total, channels, bits, 0x9E37_79B9_7F4A_7C15);
    let mut enc = FlacEncoder::new(48_000, channels, bits);
    let max = *blocks.iter().max().unwrap() as u16;
    let mut stream = enc.header(MIN_BLOCK as u16, max).to_vec();
    let mut at = 0;
    let mut coded = 0;
    for &b in blocks {
        let frame = enc.encode_frame(&input[at * channels..(at + b) * channels]);
        coded += frame.len();
        stream.extend_from_slice(&frame);
        at += b;
    }
    let raw = total * channels * bits as usize / 8;
    println!(
        "{channels} ch {bits}-bit: {raw} bytes raw → {coded} coded ({:.0}%)",
        100.0 * coded as f64 / raw as f64
    );
    let output = decode(stream, bits);
    assert_eq!(output.len(), input.len(), "sample count");
    assert!(output == input, "decoded audio differs");
}

#[test]
fn test_mono_16_bit_round_trip() {
    round_trip(1, 16, &[960; 20]);
}

#[test]
fn test_stereo_24_bit_round_trip_with_uneven_blocks() {
    round_trip(2, 24, &[960, 882, 4096, 192, 17, 960, 1000]);
}

#[test]
fn test_stereo_16_bit_silence_and_full_scale() {
    // Silence (constant subframes) next to noise that leaves no gain.
    let mut enc = FlacEncoder::new(44_100, 2, 16);
    let mut stream = enc.header(16, 882).to_vec();
    let silence = vec![0i32; 882 * 2];
    let mut x = 1u32;
    let noise: Vec<i32> = (0..882 * 2)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 16) as i16 as i32
        })
        .collect();
    stream.extend(enc.encode_frame(&silence));
    stream.extend(enc.encode_frame(&noise));
    let out = decode(stream, 16);
    assert_eq!(&out[..882 * 2], &silence[..]);
    assert_eq!(&out[882 * 2..], &noise[..]);
}
