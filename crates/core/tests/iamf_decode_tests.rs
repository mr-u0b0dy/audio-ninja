// SPDX-License-Identifier: Apache-2.0

//! IAMF files through `FileDecoder` (roadmap phase B2): length, position,
//! seek, MP4 containers and the AAC refusal. The vectors are AOM conformance
//! streams with reference renders (stereo, limiter off) from libiamf.

#![cfg(feature = "iamf")]

use audio_ninja::decode::FileDecoder;
use std::path::PathBuf;

/// The standalone vectors live with the libiamf wrapper crate.
fn vector(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../iamf/tests/data")
        .join(name)
}

fn mp4_vector(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/iamf")
        .join(name)
}

/// Reference render, channel-major, as floats.
fn reference(name: &str) -> (Vec<Vec<f32>>, u32) {
    let mut r = hound::WavReader::open(vector(name)).expect("open reference");
    let spec = r.spec();
    let channels = usize::from(spec.channels);
    let mut out = vec![Vec::new(); channels];
    for (i, s) in r.samples::<i16>().enumerate() {
        out[i % channels].push(f32::from(s.unwrap()) / 32_768.0);
    }
    (out, spec.sample_rate)
}

/// Every block from the decoder's position on, channel-major.
fn read_all(dec: &mut FileDecoder, block: usize) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::new(); dec.info().channels];
    while let Some(b) = dec.read_block(block).unwrap() {
        assert!(b.channels[0].len() <= block);
        for (o, c) in out.iter_mut().zip(b.channels) {
            o.extend(c);
        }
    }
    out
}

/// The same stream decoded in one go by the libiamf wrapper, with the
/// settings the source uses (stereo for these vectors, limiter off).
fn library_decode(name: &str) -> Vec<Vec<f32>> {
    use audio_ninja_iamf::{decode_all, DecoderConfig, Sample};
    let bytes = std::fs::read(vector(name)).unwrap();
    let config = DecoderConfig {
        peak_limiter_db: None,
        ..DecoderConfig::default()
    };
    let stream = decode_all::<i32>(&bytes, &config).unwrap();
    let mut out = vec![Vec::new(); stream.channels];
    for (i, s) in stream.samples.iter().enumerate() {
        out[i % stream.channels].push(s.to_f32());
    }
    out
}

/// Mean per-channel PSNR in dB as the AOM conformance harness computes it
/// (peak = full scale), so the threshold matches `crates/iamf` smoke tests.
fn psnr_db(got: &[Vec<f32>], want: &[Vec<f32>]) -> f64 {
    let mut total = 0.0;
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g.len(), w.len());
        let mse = g
            .iter()
            .zip(w)
            .map(|(a, b)| f64::from(a - b).powi(2))
            .sum::<f64>()
            / g.len() as f64;
        if mse == 0.0 {
            return f64::INFINITY;
        }
        // Samples are in -1..1, so full scale (peak to peak) is 2.0.
        total += 10.0 * (4.0 / mse).log10();
    }
    total / got.len() as f64
}

/// Signal-to-noise ratio of `got` against `want` in dB.
fn snr_db(got: &[f32], want: &[f32]) -> f64 {
    assert_eq!(got.len(), want.len());
    let (mut sig, mut noise) = (0.0f64, 0.0f64);
    for (g, w) in got.iter().zip(want) {
        sig += f64::from(*w).powi(2);
        noise += f64::from(g - w).powi(2);
    }
    if noise == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (sig / noise).log10()
    }
}

#[test]
fn lpcm_file_reports_its_length_and_plays_bit_exact() {
    let mut dec = FileDecoder::open(&vector("test_000003.iamf")).unwrap();
    let info = dec.info().clone();
    assert_eq!(info.sample_rate, 16_000);
    assert_eq!(info.channels, 2);
    assert_eq!(info.total_frames, Some(8_000));
    assert_eq!(info.codec, "iamf/lpcm");

    let got = read_all(&mut dec, 1024);
    assert_eq!(dec.position(), 8_000);
    let (want, rate) = reference("test_000003_reference.wav");
    assert_eq!(rate, 16_000);
    assert_eq!(got, want, "LPCM must decode bit-exact");
    // Exhausted: stays at the end.
    assert!(dec.read_block(1024).unwrap().is_none());
    assert_eq!(dec.position(), 8_000);
}

#[test]
fn opus_file_length_counts_the_trimmed_samples() {
    // 26 frames of 960 samples, 312 trimmed at the start and 648 at the end.
    let mut dec = FileDecoder::open(&vector("test_000032.iamf")).unwrap();
    assert_eq!(dec.info().sample_rate, 48_000);
    assert_eq!(dec.info().total_frames, Some(24_000));
    assert_eq!(dec.info().codec, "iamf/opus");

    let got = read_all(&mut dec, 1000);
    assert_eq!(dec.position(), 24_000);
    // Block by block, the samples are exactly what a one-shot decode gives.
    assert_eq!(got, library_decode("test_000032.iamf"));
    // And close to AOM's reference render (Opus builds differ slightly).
    let (want, _) = reference("test_000032_reference.wav");
    let psnr = psnr_db(&got, &want);
    assert!(psnr >= 30.0, "PSNR {psnr:.1} dB below 30 dB");
}

#[test]
fn obus_from_later_versions_are_skipped() {
    // The Opus stream again, with reserved OBUs between the descriptors and
    // in the first temporal unit.
    let name = "test_000116.iamf";
    let mut dec = FileDecoder::open(&vector(name)).unwrap();
    assert_eq!(dec.info().total_frames, Some(24_000));
    assert_eq!(dec.info().codec, "iamf/opus");
    assert!(read_all(&mut dec, 1000) == library_decode(name));
}

#[test]
fn flac_file_plays_its_whole_length() {
    let mut dec = FileDecoder::open(&vector("test_000072.iamf")).unwrap();
    assert_eq!(dec.info().total_frames, Some(24_000));
    assert_eq!(dec.info().codec, "iamf/flac");
    let got = read_all(&mut dec, 512);
    assert_eq!(got, library_decode("test_000072.iamf"));
    let (want, _) = reference("test_000072_reference.wav");
    assert_eq!(got[0].len(), want[0].len());
}

#[test]
fn seek_is_sample_accurate_for_lpcm() {
    let (want, _) = reference("test_000003_reference.wav");
    let mut dec = FileDecoder::open(&vector("test_000003.iamf")).unwrap();
    for target in [3_001u64, 127, 128, 7_999, 0, 5_555] {
        assert_eq!(dec.seek(target).unwrap(), target);
        assert_eq!(dec.position(), target);
        let block = dec.read_block(256).unwrap().unwrap();
        let t = target as usize;
        let n = block.channels[0].len();
        assert_eq!(n, 256.min(8_000 - t), "block length at {target}");
        for ch in 0..2 {
            assert_eq!(block.channels[ch], want[ch][t..t + n], "at {target}");
        }
        assert_eq!(dec.position(), target + n as u64);
    }
}

#[test]
fn seek_to_or_past_the_end_ends_the_stream() {
    let mut dec = FileDecoder::open(&vector("test_000003.iamf")).unwrap();
    assert_eq!(dec.seek(1_000_000).unwrap(), 8_000);
    assert!(dec.read_block(1024).unwrap().is_none());
    // And back to the start after the end.
    assert_eq!(dec.seek(0).unwrap(), 0);
    assert_eq!(read_all(&mut dec, 1024)[0].len(), 8_000);
}

#[test]
fn seek_in_opus_lands_on_the_right_audio() {
    // Opus needs a few frames before the target to settle (roll distance).
    let want = library_decode("test_000032.iamf");
    let mut dec = FileDecoder::open(&vector("test_000032.iamf")).unwrap();
    for target in [12_345u64, 961, 23_000] {
        dec.seek(target).unwrap();
        let got = read_all(&mut dec, 1024);
        let t = target as usize;
        assert_eq!(got[0].len(), 24_000 - t);
        assert_eq!(dec.position(), 24_000);
        for ch in 0..2 {
            let snr = snr_db(&got[ch], &want[ch][t..]);
            assert!(
                snr > 60.0,
                "channel {ch}: SNR {snr:.1} dB after seek to {target}"
            );
        }
    }
}

#[test]
fn fragmented_mp4_decodes_like_the_standalone_stream() {
    let mut mp4 = FileDecoder::open(&mp4_vector("test_000003_f.mp4")).unwrap();
    let mut raw = FileDecoder::open(&vector("test_000003.iamf")).unwrap();
    assert_eq!(mp4.info(), raw.info());
    assert_eq!(read_all(&mut mp4, 1024), read_all(&mut raw, 1024));
}

#[test]
fn plain_mp4_decodes_like_the_standalone_stream() {
    let mut mp4 = FileDecoder::open(&mp4_vector("test_000032_s.mp4")).unwrap();
    let mut raw = FileDecoder::open(&vector("test_000032.iamf")).unwrap();
    assert_eq!(mp4.info(), raw.info());
    assert_eq!(read_all(&mut mp4, 700), read_all(&mut raw, 700));

    // Seek works the same in the container.
    mp4.seek(10_000).unwrap();
    raw.seek(10_000).unwrap();
    assert_eq!(read_all(&mut mp4, 700), read_all(&mut raw, 700));
}

#[test]
fn aac_stream_is_refused_with_a_clear_error() {
    let err = match FileDecoder::open(&vector("test_000076.iamf")) {
        Ok(_) => panic!("AAC-LC must not open"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("AAC"), "{err}");
}

#[test]
fn cut_off_file_plays_what_is_there() {
    let bytes = std::fs::read(vector("test_000003.iamf")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cut.iamf");
    std::fs::write(&path, &bytes[..bytes.len() / 2 + 7]).unwrap();

    let mut dec = FileDecoder::open(&path).unwrap();
    let total = dec.info().total_frames.unwrap();
    assert!(total > 3_000 && total < 4_500, "total {total}");
    let got = read_all(&mut dec, 1024);
    assert_eq!(got[0].len() as u64, total);
    let (want, _) = reference("test_000003_reference.wav");
    assert_eq!(got[0], want[0][..total as usize]);
}

#[test]
fn wav_files_still_use_symphonia() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..480 {
        w.write_sample(i as i16).unwrap();
    }
    w.finalize().unwrap();
    let dec = FileDecoder::open(&path).unwrap();
    assert_eq!(dec.info().codec, "pcm_s16le");
    assert_eq!(dec.info().total_frames, Some(480));
}
