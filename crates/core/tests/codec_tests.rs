// SPDX-License-Identifier: Apache-2.0

//! Every format D2 turns on decodes the fixtures in `tests/fixtures/`.

use std::path::PathBuf;

use audio_ninja::decode::FileDecoder;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Decode the whole file; channel-major samples.
fn decode_all(name: &str) -> (u32, Vec<Vec<f32>>, String) {
    let mut d = FileDecoder::open(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let info = d.info().clone();
    let mut out = vec![Vec::new(); info.channels];
    while let Some(b) = d.read_block(1024).unwrap() {
        for (o, c) in out.iter_mut().zip(b.channels) {
            o.extend(c);
        }
    }
    (info.sample_rate, out, info.codec)
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Frequency from upward zero crossings over the steady middle of a tone.
fn frequency(x: &[f32], rate: u32) -> f32 {
    let mid = &x[x.len() / 4..x.len() * 3 / 4];
    let ups = mid.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    ups as f32 * rate as f32 / mid.len() as f32
}

fn check_stereo_tone(name: &str, codec: &str, rate: u32) {
    let (r, ch, c) = decode_all(name);
    assert_eq!(r, rate, "{name} rate");
    assert_eq!(c, codec, "{name} codec");
    assert_eq!(ch.len(), 2, "{name} channels");
    let secs = ch[0].len() as f32 / r as f32;
    // Encoders add a little padding; the tone is 0.5 s.
    assert!((0.45..0.65).contains(&secs), "{name}: {secs} s");
    let (l, rt) = (frequency(&ch[0], r), frequency(&ch[1], r));
    assert!((l - 440.0).abs() < 15.0, "{name}: left {l} Hz");
    assert!((rt - 660.0).abs() < 15.0, "{name}: right {rt} Hz");
    // FFmpeg's sine is at 1/8 full scale: RMS 0.088.
    assert!(rms(&ch[0]) > 0.05, "{name}: too quiet");
}

#[test]
fn mp3_decodes() {
    check_stereo_tone("tone.mp3", "mp3", 44_100);
}

#[test]
fn aac_in_mp4_decodes() {
    check_stereo_tone("tone.m4a", "aac", 44_100);
}

#[test]
fn aac_adts_decodes() {
    check_stereo_tone("tone.aac", "aac", 44_100);
}

#[test]
fn vorbis_decodes() {
    check_stereo_tone("tone.ogg", "vorbis", 44_100);
}

#[test]
fn alac_decodes() {
    check_stereo_tone("tone-alac.m4a", "alac", 44_100);
}

#[test]
fn opus_decodes_and_drops_pre_skip() {
    check_stereo_tone("tone.opus", "opus", 48_000);
    // The encoder's pre-skip (312 frames) is not played as leading silence.
    let (_, ch, _) = decode_all("tone.opus");
    let first_loud = ch[0].iter().position(|v| v.abs() > 0.05).unwrap();
    assert!(first_loud < 200, "starts {first_loud} frames late");
}

#[test]
fn opus_5_1_comes_out_in_symphonia_channel_order() {
    let (rate, ch, codec) = decode_all("tone-5.1.opus");
    assert_eq!((rate, codec.as_str(), ch.len()), (48_000, "opus", 6));
    // Made with FL = 1, FR = 0.5, FC = 0.25 and the rest silent. symphonia
    // orders channels FL FR FC LFE RL RR; Opus sends FL FC FR RL RR LFE.
    let levels: Vec<f32> = ch.iter().map(|c| rms(c)).collect();
    assert!(levels[0] > levels[1] * 1.5, "{levels:?}");
    assert!(levels[1] > levels[2] * 1.5, "{levels:?}");
    assert!(levels[2] > 0.02, "{levels:?}");
    for l in &levels[3..] {
        assert!(*l < 0.01, "{levels:?}");
    }
}

/// `album-1` and `album-2` are one tone, cut where no packet ends: each file
/// is as long as what was cut off, and one goes on where the other stops.
#[test]
fn an_album_in_two_files_has_no_gap() {
    for (ext, rate, cut, all) in [
        ("mp3", 44_100, 20_000, 44_100),
        ("m4a", 44_100, 20_000, 44_100),
        ("ogg", 44_100, 20_000, 44_100),
        ("opus", 48_000, 22_000, 48_000),
    ] {
        let (_, one, _) = decode_all(&format!("album-1.{ext}"));
        let (_, two, _) = decode_all(&format!("album-2.{ext}"));
        assert_eq!(
            (one[0].len(), one[0].len() + two[0].len()),
            (cut, all),
            "{ext}"
        );
        let joined = [&one[0][..], &two[0][..]].concat();
        // 10 ms on either side of the cut, where packets that are missing or
        // silence that was left in would put it out of step.
        let off = (cut - rate / 100..cut + rate / 100)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let tone = 16_000.0 / 32_768.0 * (std::f64::consts::TAU * 440.0 * t).sin();
                (f64::from(joined[i]) - tone).abs()
            })
            .fold(0.0, f64::max);
        // As much as the encoders change the tone elsewhere, or little more.
        assert!(off < 0.35, "{ext} is {off} off at the cut");
        let quiet = joined
            .chunks(rate / 440 + 1)
            .filter(|c| c.len() > rate / 441)
            .any(|c| c.iter().all(|x| x.abs() < 0.3));
        assert!(!quiet, "{ext} has a gap");
    }
}

/// Going back to the start gives the same start as opening the file.
#[test]
fn the_start_is_the_same_after_a_seek() {
    for name in ["album-2.mp3", "album-2.m4a", "album-2.ogg", "tone-alac.m4a"] {
        let mut d = FileDecoder::open(&fixture(name)).unwrap();
        d.prepare(3000).unwrap();
        let first = d.read_block(2048).unwrap().unwrap();
        d.read_block(5000).unwrap();
        assert_eq!(d.seek(0).unwrap(), 0);
        let again = d.read_block(2048).unwrap().unwrap();
        let apart = first.channels[0]
            .iter()
            .zip(&again.channels[0])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        // AAC puts some noise in, which is never the same twice.
        assert!(apart < 0.02, "{name}: {apart}");
    }
}
