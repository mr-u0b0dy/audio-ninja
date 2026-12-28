// SPDX-License-Identifier: Apache-2.0

//! Smoke tests: decode tiny AOM conformance vectors and compare with the
//! reference renders shipped next to them in the libiamf repository.
//!
//! The vectors (`tests/data/test_*.iamf`) and reference WAVs come from
//! AOMediaCodec/libiamf v2.0.1 `tests/`, BSD-3-Clause-Clear. The full
//! conformance suite is phase B4.

use audio_ninja_iamf::{
    decode_all, Configure, Decoder, DecoderConfig, Error, OutputRate, Sample, SoundSystem,
};
use std::path::PathBuf;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(data(name)).unwrap_or_else(|e| panic!("read {name}: {e}"))
}

/// Interleaved 16-bit samples, channel count and rate of a reference WAV.
fn reference(name: &str) -> (Vec<i16>, u16, u32) {
    let mut reader = hound::WavReader::open(data(name)).expect("open reference wav");
    let spec = reader.spec();
    assert_eq!(spec.bits_per_sample, 16, "reference is 16-bit");
    let samples = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .expect("read reference samples");
    (samples, spec.channels, spec.sample_rate)
}

/// Mean per-channel PSNR in dB, computed as the AOM conformance harness does
/// (`tests/dsp_utils.py`): peak = 2^16 - 1 for 16-bit audio.
fn psnr_db(decoded: &[i16], reference: &[i16], channels: usize) -> f64 {
    assert_eq!(decoded.len(), reference.len());
    let peak = 65_535.0f64;
    let mut total = 0.0;
    for ch in 0..channels {
        let (mut sum, mut n) = (0.0f64, 0usize);
        for (a, b) in decoded
            .iter()
            .skip(ch)
            .step_by(channels)
            .zip(reference.iter().skip(ch).step_by(channels))
        {
            let d = f64::from(*a) - f64::from(*b);
            sum += d * d;
            n += 1;
        }
        let mse = sum / n as f64;
        if mse == 0.0 {
            return f64::INFINITY;
        }
        total += 10.0 * (peak * peak / mse).log10();
    }
    total / channels as f64
}

/// Settings the AOM conformance harness used for the reference renders:
/// stereo, the stream's own rate, peak limiter off.
fn stereo() -> DecoderConfig {
    DecoderConfig {
        layout: SoundSystem::Stereo,
        peak_limiter_db: None,
        ..DecoderConfig::default()
    }
}

#[test]
fn lpcm_stereo_vector_matches_reference_bit_for_bit() {
    let stream = decode_all::<i16>(&read("test_000003.iamf"), &stereo()).expect("decode");
    let (want, channels, rate) = reference("test_000003_reference.wav");

    assert_eq!(stream.channels, usize::from(channels));
    assert_eq!(stream.sample_rate, rate);
    assert_eq!(stream.samples.len(), want.len(), "sample count");
    assert!(stream.samples == want, "LPCM decode must be bit-exact");
}

#[test]
fn flac_stereo_vector_matches_reference_bit_for_bit() {
    let stream = decode_all::<i16>(&read("test_000072.iamf"), &stereo()).expect("decode");
    let (want, channels, rate) = reference("test_000072_reference.wav");

    assert_eq!(stream.channels, usize::from(channels));
    assert_eq!(stream.sample_rate, rate);
    assert_eq!(stream.samples.len(), want.len(), "sample count");
    assert!(stream.samples == want, "FLAC decode must be bit-exact");
}

#[test]
fn opus_stereo_vector_is_close_to_reference() {
    let stream = decode_all::<i16>(&read("test_000032.iamf"), &stereo()).expect("decode");
    let (want, channels, rate) = reference("test_000032_reference.wav");

    assert_eq!(stream.channels, usize::from(channels));
    assert_eq!(stream.sample_rate, rate);
    assert_eq!(stream.samples.len(), want.len(), "sample count");
    // 30 dB is the AOM conformance harness threshold for lossy codecs.
    let psnr = psnr_db(&stream.samples, &want, stream.channels);
    assert!(psnr >= 30.0, "PSNR {psnr:.1} dB below 30 dB");
    assert!(stream.samples.iter().any(|&s| s != 0), "not silence");
}

#[test]
fn stream_info_describes_the_vector() {
    let stream = decode_all::<i16>(&read("test_000003.iamf"), &stereo()).expect("decode");
    let info = &stream.info;
    assert_eq!(info.sample_rate, 16_000);
    assert_eq!(stream.sample_rate, 16_000, "native rate by default");
    assert!(info.max_frame_size > 0);
    assert_eq!(info.audio_elements.len(), 1);
    assert_eq!(info.audio_elements[0].num_channels, 2);
    assert_eq!(info.mix_presentations.len(), 1);
    assert_eq!(info.mix_presentations[0].id, 42);
}

#[test]
fn thirty_two_bit_output_is_the_sixteen_bit_output_shifted() {
    let bytes = read("test_000003.iamf");
    let s16 = decode_all::<i16>(&bytes, &stereo()).expect("decode i16");
    let s32 = decode_all::<i32>(&bytes, &stereo()).expect("decode i32");
    assert_eq!(s16.samples.len(), s32.samples.len());
    // libiamf rounds to 16 bits, so allow one step of difference.
    for (a, b) in s16.samples.iter().zip(&s32.samples) {
        assert!((i32::from(*a) - (b >> 16)).abs() <= 1, "{a} vs {b}");
    }
    // And the float view is in range.
    let f: Vec<f32> = s32.samples.iter().map(|s| s.to_f32()).collect();
    assert!(f.iter().all(|x| (-1.0..=1.0).contains(x)));
}

/// Feeds the stream in small pieces, as a network source or file reader would.
fn decode_in_chunks(bytes: &[u8], chunk: usize) -> Vec<i16> {
    let mut dec = Decoder::<i16>::new(&stereo()).expect("open");
    let mut pending: Vec<u8> = Vec::new();
    let mut out = Vec::new();
    let mut pcm = Vec::new();
    let mut configured = false;

    for piece in bytes.chunks(chunk) {
        pending.extend_from_slice(piece);
        if !configured {
            match dec.configure(&pending).expect("configure") {
                Configure::Ready { consumed } => {
                    pending.drain(..consumed);
                    configured = true;
                    pcm = vec![0i16; dec.frame_buffer_len().expect("buffer len")];
                }
                Configure::NeedMoreData { consumed } => {
                    pending.drain(..consumed);
                    continue;
                }
            }
        }
        loop {
            let got = dec.decode(&pending, &mut pcm).expect("decode");
            pending.drain(..got.consumed);
            out.extend_from_slice(&pcm[..got.frames * dec.channels()]);
            if got.consumed == 0 || pending.is_empty() {
                break;
            }
        }
    }
    loop {
        let frames = dec.flush(&mut pcm).expect("flush");
        if frames == 0 {
            break;
        }
        out.extend_from_slice(&pcm[..frames * dec.channels()]);
    }
    out
}

#[test]
fn chunked_input_gives_the_same_output_as_one_buffer() {
    let bytes = read("test_000003.iamf");
    let whole = decode_all::<i16>(&bytes, &stereo())
        .expect("decode")
        .samples;
    for chunk in [997, 64, 7] {
        assert!(
            decode_in_chunks(&bytes, chunk) == whole,
            "chunk size {chunk} changed the output"
        );
    }
}

#[test]
fn aac_stream_is_reported_unsupported_not_a_crash() {
    let err =
        decode_all::<i16>(&read("test_000076.iamf"), &stereo()).expect_err("AAC-LC is not built");
    assert!(
        matches!(err, Error::UnsupportedCodec { .. }),
        "unexpected error: {err:?}"
    );
}

#[test]
fn garbage_input_is_an_error_not_a_crash() {
    let junk: Vec<u8> = (0..4096u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    assert!(decode_all::<i16>(&junk, &stereo()).is_err());
    assert!(decode_all::<i16>(&[], &stereo()).is_err());
}

#[test]
fn fixed_output_rate_resamples() {
    let config = DecoderConfig {
        sample_rate: OutputRate::Hz(48_000),
        ..stereo()
    };
    let stream = decode_all::<i16>(&read("test_000003.iamf"), &config).expect("decode");
    let (want, _, rate) = reference("test_000003_reference.wav");
    assert_eq!(rate, 16_000);
    assert_eq!(stream.sample_rate, 48_000);
    // Three times as many frames, give or take the resampler's edges.
    let ratio = stream.samples.len() as f64 / want.len() as f64;
    assert!((ratio - 3.0).abs() < 0.05, "ratio {ratio}");
}

#[test]
fn decoder_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Decoder<i16>>();
    assert_send::<Decoder<i32>>();
}

#[test]
fn surround_output_layout_has_the_right_channel_count() {
    let config = DecoderConfig {
        layout: SoundSystem::Surround5_1,
        ..DecoderConfig::default()
    };
    let stream = decode_all::<i16>(&read("test_000003.iamf"), &config).expect("decode");
    assert_eq!(stream.channels, 6);
    assert_eq!(stream.samples.len() % 6, 0);
    assert!(stream.samples.iter().any(|&s| s != 0));
}
