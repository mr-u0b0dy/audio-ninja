// SPDX-License-Identifier: Apache-2.0

//! The click-track analysis against synthetic recordings with known delays.

use audio_ninja::measure::{add_click, analyze, detect_clicks, ClickTrack, MeasureError};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

/// A mono "recording" of `track` where channel `c` arrives `delays_ms[c]`
/// late with gain `gains[c]`, starting `start_s` into the track, with white
/// noise of the given amplitude.
fn record(
    track: &ClickTrack,
    rate: u32,
    delays_ms: &[f64],
    gains: &[f64],
    start_s: f64,
    noise: f32,
    seed: u64,
) -> Vec<f32> {
    let frames = ((track.duration_s() - start_s) * rate as f64) as usize;
    let mut rng = StdRng::seed_from_u64(seed);
    let mut out: Vec<f32> = (0..frames)
        .map(|_| noise * rng.random_range(-1.0f32..1.0))
        .collect();
    for round in 0..track.rounds {
        for c in 0..track.channels {
            let t = track.click_time(round, c) + delays_ms[c] / 1000.0 - start_s;
            add_click(&mut out, 1, 0, rate, t, gains[c]);
        }
    }
    out
}

#[test]
fn test_reports_known_delays_within_50us() {
    let delays = [0.0, 1.234, 3.5, 0.021, 12.75, -0.4];
    let gains = [1.0, 0.3, -0.5, 0.8, 0.15, 1.0]; // one reversed polarity
    for rate in [44_100, 48_000] {
        let track = ClickTrack {
            rounds: 3,
            spacing_s: 0.25,
            ..ClickTrack::new(rate, delays.len())
        };
        let rec = record(&track, rate, &delays, &gains, 0.3721, 0.01, 7);
        let report = analyze(&rec, rate, &track).unwrap();
        assert_eq!(report.clicks_found, report.clicks_expected);
        for ch in &report.channels {
            let want = delays[ch.channel] - delays[0];
            assert!(
                (ch.offset_ms - want).abs() < 0.05,
                "rate {rate} ch {}: {} ms vs {want} ms",
                ch.channel,
                ch.offset_ms
            );
            assert_eq!(ch.rounds, track.rounds);
            assert!(ch.spread_ms < 0.05, "spread {}", ch.spread_ms);
        }
    }
}

#[test]
fn test_repeatable() {
    let delays = [0.0, 2.0, 5.5];
    let gains = [1.0, 1.0, 1.0];
    let track = ClickTrack::new(48_000, 3);
    let rec = record(&track, 48_000, &delays, &gains, 0.1, 0.02, 1);
    let a = analyze(&rec, 48_000, &track).unwrap();
    let b = analyze(&rec, 48_000, &track).unwrap();
    assert_eq!(a, b);
}

#[test]
fn test_missing_speaker_is_reported_not_guessed() {
    let delays = [0.0, 1.0, 2.0];
    let gains = [1.0, 0.0, 1.0]; // channel 1 is silent
    let track = ClickTrack::new(48_000, 3);
    let rec = record(&track, 48_000, &delays, &gains, 0.0, 0.001, 3);
    let report = analyze(&rec, 48_000, &track).unwrap();
    assert_eq!(report.channels[1].rounds, 0);
    assert_eq!(report.channels[2].rounds, track.rounds);
    assert!((report.channels[2].offset_ms - 2.0).abs() < 0.05);
    assert_eq!(report.clicks_found, 2 * track.rounds);
}

#[test]
fn test_echo_is_ignored() {
    // A reflection 8 ms later at half level must not count as a click.
    let rate = 48_000;
    let mut rec = vec![0.0f32; rate as usize];
    add_click(&mut rec, 1, 0, rate, 0.25, 1.0);
    add_click(&mut rec, 1, 0, rate, 0.258, 0.5);
    let onsets = detect_clicks(&rec, rate, 0.1, 0.25);
    assert_eq!(onsets.len(), 1);
    assert!((onsets[0] - 0.25).abs() < 1e-6, "{}", onsets[0]);
}

#[test]
fn test_silence_is_an_error() {
    let track = ClickTrack::new(48_000, 2);
    assert_eq!(
        analyze(&vec![0.0; 48_000], 48_000, &track),
        Err(MeasureError::NoClicks)
    );
}

#[test]
fn test_rendered_track_round_trips() {
    // Each channel of the rendered track, mixed down, analyses to zero.
    let track = ClickTrack {
        rounds: 3,
        ..ClickTrack::new(48_000, 4)
    };
    let rendered = track.render();
    let mono: Vec<f32> = rendered.chunks(4).map(|f| f.iter().sum()).collect();
    let report = analyze(&mono, 48_000, &track).unwrap();
    for ch in &report.channels {
        assert!(ch.offset_ms.abs() < 0.01, "{:?}", ch);
    }
}
