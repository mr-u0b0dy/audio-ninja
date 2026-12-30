// SPDX-License-Identifier: Apache-2.0

use audio_ninja::decode::FileDecoder;
use audio_ninja::spatial::labels_for_count;
use std::path::{Path, PathBuf};

fn sine(i: usize, ch: usize, sr: u32, amp: f32) -> f32 {
    let freq = 440.0 * (ch as f32 + 1.0);
    amp * (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin()
}

fn write_i16_wav(path: &Path, sr: u32, channels: u16, frames: usize, amp: f32) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..frames {
        for ch in 0..channels as usize {
            w.write_sample((sine(i, ch, sr, amp) * 32767.0) as i16)
                .unwrap();
        }
    }
    w.finalize().unwrap();
}

fn write_f32_wav(path: &Path, sr: u32, channels: u16, frames: usize, amp: f32) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: sr,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..frames {
        for ch in 0..channels as usize {
            w.write_sample(sine(i, ch, sr, amp)).unwrap();
        }
    }
    w.finalize().unwrap();
}

fn temp_path(dir: &tempfile::TempDir, name: &str) -> PathBuf {
    dir.path().join(name)
}

#[test]
fn test_decode_reports_info() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "info.wav");
    write_i16_wav(&path, 48000, 2, 10_000, 0.5);

    let dec = FileDecoder::open(&path).unwrap();
    let info = dec.info();
    assert_eq!(info.sample_rate, 48000);
    assert_eq!(info.channels, 2);
    assert_eq!(info.total_frames, Some(10_000));
    assert!(info.codec.starts_with("pcm"), "codec {}", info.codec);
}

#[test]
fn test_decode_reads_all_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "all.wav");
    write_i16_wav(&path, 48000, 2, 10_000, 0.5);

    let mut dec = FileDecoder::open(&path).unwrap();
    let mut total = 0;
    let mut last = 0;
    while let Some(block) = dec.read_block(1024).unwrap() {
        assert_eq!(block.channels.len(), 2);
        assert_eq!(block.channels[0].len(), block.channels[1].len());
        last = block.frame_len();
        total += last;
    }
    assert_eq!(total, 10_000);
    assert_eq!(last, 10_000 % 1024);
    assert_eq!(dec.position(), 10_000);
    assert!(dec.read_block(1024).unwrap().is_none());
}

#[test]
fn test_decode_i16_values_match() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "vals.wav");
    write_i16_wav(&path, 48000, 2, 2048, 0.5);

    let mut dec = FileDecoder::open(&path).unwrap();
    let block = dec.read_block(2048).unwrap().unwrap();
    assert_eq!(block.channels.len(), 2);
    for i in (0..2048).step_by(97) {
        for (ch, channel) in block.channels.iter().enumerate() {
            let expected = (sine(i, ch, 48000, 0.5) * 32767.0) as i16 as f32 / 32768.0;
            assert!(
                (channel[i] - expected).abs() < 2.0 / 32768.0,
                "frame {i} ch {ch}"
            );
        }
    }
}

#[test]
fn test_decode_float_wav() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "float.wav");
    write_f32_wav(&path, 44100, 1, 4096, 0.25);

    let mut dec = FileDecoder::open(&path).unwrap();
    assert_eq!(dec.info().sample_rate, 44100);
    let block = dec.read_block(4096).unwrap().unwrap();
    for i in (0..4096).step_by(101) {
        assert!((block.channels[0][i] - sine(i, 0, 44100, 0.25)).abs() < 1e-6);
    }
}

#[test]
fn test_decode_seek_accurate() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "seek.wav");
    write_f32_wav(&path, 48000, 2, 48_000, 0.5);

    let mut dec = FileDecoder::open(&path).unwrap();
    dec.read_block(1024).unwrap();
    assert_eq!(dec.seek(24_000).unwrap(), 24_000);
    assert_eq!(dec.position(), 24_000);

    let block = dec.read_block(16).unwrap().unwrap();
    for i in 0..16 {
        assert!((block.channels[0][i] - sine(24_000 + i, 0, 48000, 0.5)).abs() < 1e-6);
        assert!((block.channels[1][i] - sine(24_000 + i, 1, 48000, 0.5)).abs() < 1e-6);
    }

    // Seeking backwards works too.
    dec.seek(100).unwrap();
    let block = dec.read_block(1).unwrap().unwrap();
    assert!((block.channels[0][0] - sine(100, 0, 48000, 0.5)).abs() < 1e-6);
}

#[test]
fn test_decode_seek_past_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "end.wav");
    write_i16_wav(&path, 48000, 2, 4800, 0.5);

    let mut dec = FileDecoder::open(&path).unwrap();
    assert_eq!(dec.seek(1_000_000_000).unwrap(), 4800);
    assert!(dec.read_block(1024).unwrap().is_none());

    // Recover by seeking back into the stream.
    dec.seek(0).unwrap();
    assert_eq!(dec.read_block(1024).unwrap().unwrap().frame_len(), 1024);
}

#[test]
fn test_decode_not_audio() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "notes.txt");
    std::fs::write(&path, "this is not audio").unwrap();
    assert!(FileDecoder::open(&path).is_err());
}

#[test]
fn test_decode_missing_file() {
    assert!(FileDecoder::open(Path::new("/nonexistent/audio.wav")).is_err());
}

#[test]
fn test_decode_six_channels() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "surround.wav");
    write_i16_wav(&path, 48000, 6, 2000, 0.3);

    let mut dec = FileDecoder::open(&path).unwrap();
    assert_eq!(dec.info().channels, 6);
    let block = dec.read_block(512).unwrap().unwrap();
    assert_eq!(block.channels.len(), 6);
}

/// Music that has ended can be played again, from any place.
#[test]
fn test_decode_seek_back_after_the_end() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for name in [
        "tone.m4a",
        "tone-alac.m4a",
        "tone.mp3",
        "tone.ogg",
        "tone.opus",
    ] {
        let mut dec = FileDecoder::open(&fixtures.join(name)).unwrap();
        while dec.read_block(4096).unwrap().is_some() {}

        for frame in [0, 2000] {
            assert_eq!(dec.seek(frame).unwrap(), frame, "{name}");
            let block = dec.read_block(1024).unwrap().unwrap();
            assert_eq!(block.frame_len(), 1024, "{name} from {frame}");
        }
    }
}

/// 22.2: more channels than the header's mask of speakers has names for.
#[test]
fn test_decode_24_channels() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir, "22.2.wav");
    for float in [false, true] {
        if float {
            write_f32_wav(&path, 48000, 24, 3000, 0.5);
        } else {
            write_i16_wav(&path, 48000, 24, 3000, 0.5);
        }

        let mut dec = FileDecoder::open(&path).unwrap();
        assert_eq!(dec.info().channels, 24);
        assert_eq!(dec.info().total_frames, Some(3000));
        assert_eq!(dec.info().channel_labels, labels_for_count(24).unwrap());

        assert_eq!(dec.seek(1000).unwrap(), 1000);
        let block = dec.read_block(500).unwrap().unwrap();
        for (ch, samples) in block.channels.iter().enumerate() {
            for (i, &x) in samples.iter().enumerate() {
                let want = sine(1000 + i, ch, 48000, 0.5);
                assert!((x - want).abs() < 1e-3, "channel {ch}, frame {i}");
            }
        }
    }
}
