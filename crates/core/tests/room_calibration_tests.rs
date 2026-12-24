// SPDX-License-Identifier: Apache-2.0

//! Room measurement on synthetic rooms with known delays, levels, a
//! reflection and a room mode, recorded with noise through a chain whose
//! latency the solver is not told.

use std::time::Duration;

use audio_ninja::calibration::*;
use audio_ninja::dsp::{Biquad, PeqBand};

const SR: u32 = 48_000;
/// Output + input latency of the playback/recording chain; unknown to the solver.
const CHAIN_MS: f64 = 12.3;

/// A band-limited impulse of `gain` at a fractional `delay` (samples).
fn impulse(len: usize, delay: f64, gain: f32) -> Vec<f32> {
    let mut ir = vec![0.0f32; len];
    let centre = delay.floor() as isize;
    for k in -64..=64isize {
        let i = centre + k;
        if i < 0 || i as usize >= len {
            continue;
        }
        let x = i as f64 - delay;
        let sinc = if x.abs() < 1e-12 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        };
        let window = 0.5 * (1.0 + (std::f64::consts::PI * x / 65.0).cos());
        ir[i as usize] += (sinc * window) as f32 * gain;
    }
    ir
}

struct Speaker {
    id: &'static str,
    lfe: bool,
    distance_ms: f64,
    gain_db: f32,
    mode: Option<PeqBand>,
}

/// The speaker's impulse response at the microphone: direct sound, one
/// reflection 4.7 ms later at −10.5 dB, and an optional room mode.
fn room_ir(s: &Speaker) -> Vec<f32> {
    room_ir_after(s, 0.0)
}

/// [`room_ir`], `extra` samples later.
fn room_ir_after(s: &Speaker, extra: f64) -> Vec<f32> {
    let len = SR as usize;
    let gain = 10f32.powf(s.gain_db / 20.0);
    let at = |ms: f64| ms * SR as f64 / 1000.0 + extra;
    let direct = impulse(len, at(CHAIN_MS + s.distance_ms), gain);
    let reflection = impulse(len, at(CHAIN_MS + s.distance_ms + 4.7), gain * 0.3);
    let mut ir: Vec<f32> = direct.iter().zip(&reflection).map(|(a, b)| a + b).collect();
    if let Some(band) = s.mode {
        let mut f = Biquad::peq(&band, SR);
        ir.iter_mut().for_each(|x| *x = f.process(*x));
    }
    ir
}

/// What the microphone records while the sweep plays: the sweep through the
/// room, then one second of decay, with noise at −80 dBFS.
fn record(sweep: &[f32], ir: &[f32]) -> Vec<f32> {
    let mut rec = convolve(sweep, ir);
    rec.truncate(sweep.len() + SR as usize);
    let mut seed: u32 = 0x1234_5678;
    for x in &mut rec {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *x += ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 2e-4;
    }
    rec
}

fn sweep() -> Vec<f32> {
    generate_log_sweep(SR, Duration::from_secs(2), 20, 20_000)
}

#[test]
fn test_deconvolution_recovers_a_delayed_impulse() {
    let sweep = sweep();
    let h = impulse(4800, 123.4, 0.5);
    let rec = convolve(&sweep, &h);
    let ir = deconvolve(&rec, &sweep, 4800);
    let peak = peak_position(&ir).unwrap();
    // Parabolic interpolation is within a quarter sample (5 µs at 48 kHz).
    assert!((peak - 123.4).abs() < 0.25, "peak at {peak}");
    // A fractional delay spreads the peak over samples; the level in band
    // is the impulse's gain, 0.5 (−6.02 dB).
    let level = analyze_ir(&ir, SR, MAIN_LEVEL_BAND_HZ).unwrap().level_db;
    assert!((level + 6.02).abs() < 0.2, "level {level} dB");
}

#[test]
fn test_flat_response_reads_flat() {
    let ir = impulse(SR as usize / 2, 100.0, 1.0);
    let a = analyze_ir(&ir, SR, MAIN_LEVEL_BAND_HZ).unwrap();
    assert!(a.level_db.abs() < 0.2, "level {}", a.level_db);
    for (f, db) in a.response.freqs.iter().zip(&a.response.db) {
        if (30.0..15_000.0).contains(f) {
            assert!(db.abs() < 0.5, "{f} Hz reads {db} dB");
        }
    }
    let flat = auto_peq(&a.response, a.level_db, SR, &AutoEqOptions::default());
    assert!(flat.is_empty(), "no EQ for a flat speaker: {flat:?}");
}

#[test]
fn test_room_solution_lines_up_levels_and_cuts_the_mode() {
    let mode = PeqBand {
        freq_hz: 60.0,
        gain_db: 9.0,
        q: 5.0,
    };
    let speakers = [
        Speaker {
            id: "FL",
            lfe: false,
            distance_ms: 3.0,
            gain_db: 0.0,
            mode: Some(mode),
        },
        Speaker {
            id: "FR",
            lfe: false,
            distance_ms: 5.5,
            gain_db: -3.0,
            mode: None,
        },
        Speaker {
            id: "C",
            lfe: false,
            distance_ms: 2.0,
            gain_db: -1.5,
            mode: None,
        },
        Speaker {
            id: "LFE",
            lfe: true,
            distance_ms: 6.0,
            gain_db: -5.0,
            mode: None,
        },
    ];
    let sweep = sweep();
    let measurements: Vec<SpeakerMeasurement> = speakers
        .iter()
        .map(|s| measure_speaker(s.id, s.lfe, &record(&sweep, &room_ir(s)), &sweep, SR).unwrap())
        .collect();
    let solution = solve_room(&measurements, SR);

    // Every speaker is lined up with the farthest (the LFE at 6 ms).
    for (s, c) in speakers.iter().zip(&solution) {
        let expect = 6.0 - s.distance_ms;
        assert!(
            (c.delay_ms as f64 - expect).abs() < 0.05,
            "{}: delay {} ms, expected {expect}",
            s.id,
            c.delay_ms
        );
        // The chain latency is in the arrival, not in the correction.
        assert!((c.arrival_ms - (CHAIN_MS + s.distance_ms)).abs() < 0.05);
    }

    // Every speaker is brought down to the quietest (the LFE at −5 dB).
    // The LFE is levelled in its own band, where the reflection's comb sums
    // differently than in the mid-range, so it gets the ±1 dB target; the
    // full-range speakers match each other within 0.5 dB.
    for (s, c) in speakers.iter().zip(&solution) {
        let expect = -5.0 - s.gain_db;
        assert!(
            (c.trim_db - expect).abs() < 1.0,
            "{}: trim {} dB, expected {expect}",
            s.id,
            c.trim_db
        );
    }
    for (i, a) in speakers.iter().enumerate().filter(|(_, s)| !s.lfe) {
        for (j, b) in speakers.iter().enumerate().filter(|(_, s)| !s.lfe) {
            let got = solution[i].trim_db - solution[j].trim_db;
            let expect = b.gain_db - a.gain_db;
            assert!((got - expect).abs() < 0.5, "{} vs {}: {got}", a.id, b.id);
        }
    }

    // The 60 Hz mode on FL is cut; the others need no EQ.
    let fl = &solution[0];
    assert!(
        fl.peq
            .iter()
            .any(|b| (54.0..66.0).contains(&b.freq_hz) && (-10.5..-6.0).contains(&b.gain_db)),
        "FL EQ: {:?}",
        fl.peq
    );
    for c in &solution[1..] {
        assert!(c.peq.is_empty(), "{}: {:?}", c.speaker_id, c.peq);
    }

    // With its EQ applied, FL's low end stays within 3 dB above its level.
    let mut ir = room_ir(&speakers[0]);
    for band in &fl.peq {
        let mut f = Biquad::peq(band, SR);
        ir.iter_mut().for_each(|x| *x = f.process(*x));
    }
    let after = measure_speaker("FL", false, &record(&sweep, &ir), &sweep, SR).unwrap();
    let a = &after.analysis;
    let worst = a
        .response
        .freqs
        .iter()
        .zip(&a.response.db)
        .filter(|(f, _)| (20.0..=500.0).contains(*f))
        .map(|(_, db)| db - a.level_db)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(worst < 3.0, "residual peak {worst} dB");
}

fn three_speakers() -> Vec<Speaker> {
    vec![
        Speaker {
            id: "FL",
            lfe: false,
            distance_ms: 3.0,
            gain_db: 0.0,
            mode: Some(PeqBand {
                freq_hz: 60.0,
                gain_db: 9.0,
                q: 5.0,
            }),
        },
        Speaker {
            id: "FR",
            lfe: false,
            distance_ms: 5.5,
            gain_db: -3.0,
            mode: None,
        },
        Speaker {
            id: "LFE",
            lfe: true,
            distance_ms: 4.0,
            gain_db: -5.0,
            mode: None,
        },
    ]
}

/// A recording of the whole sequence: it starts `latency_s` before the
/// first sweep, and the recorder's clock runs `drift_ppm` fast.
fn record_sequence(
    seq: &SweepSequence,
    room: &[Speaker],
    signal: &[f32],
    latency_s: f64,
    drift_ppm: f64,
) -> Vec<f32> {
    let latency = latency_s * SR as f64;
    let mut rec = vec![0.0f32; seq.total_frames as usize + (latency as usize) + SR as usize];
    for (step, &start) in seq.starts.iter().enumerate() {
        let speaker = &room[seq.step_speaker(step)];
        // Drift moves each sweep by a fraction of a sample per second.
        let extra = latency + (start as f64 + latency) * drift_ppm * 1e-6;
        let heard = convolve(signal, &room_ir_after(speaker, extra));
        for (r, h) in rec[start as usize..].iter_mut().zip(&heard) {
            *r += h;
        }
    }
    let mut seed: u32 = 0x9e37_79b9;
    for x in &mut rec {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *x += ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 2e-4;
    }
    rec
}

#[test]
fn test_sequence_finds_every_speaker_despite_latency_and_drift() {
    let room = three_speakers();
    let seq = SweepSequence::new(
        room.iter().map(|s| (s.id.to_string(), s.lfe)).collect(),
        1.5,
        1.0,
        SR,
    );
    assert_eq!(seq.starts.len(), 4, "every speaker, then the first again");
    assert_eq!(seq.step_speaker(3), 0);
    assert_eq!(seq.step_at(seq.starts[2] + 10), Some(2));
    assert_eq!(seq.step_at(seq.total_frames), None);

    let signal = seq.signal(-12.0);
    let rec = record_sequence(&seq, &room, &signal, 0.37, 100.0);
    let result = analyze_sequence(&rec, &seq).unwrap();
    assert!(
        (result.drift_ppm - 100.0).abs() < 5.0,
        "drift {} ppm",
        result.drift_ppm
    );
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);

    let solution = solve_room(&result.measurements, SR);
    // Lined up with FR, the farthest at 5.5 ms.
    for (s, c) in room.iter().zip(&solution) {
        let expect = 5.5 - s.distance_ms;
        assert!(
            (c.delay_ms as f64 - expect).abs() < 0.05,
            "{}: delay {} ms, expected {expect}",
            s.id,
            c.delay_ms
        );
        let expect = -5.0 - s.gain_db;
        assert!(
            (c.trim_db - expect).abs() < 1.0,
            "{}: trim {} dB, expected {expect}",
            s.id,
            c.trim_db
        );
    }
    assert!(solution[0]
        .peq
        .iter()
        .any(|b| (54.0..66.0).contains(&b.freq_hz)));
}

#[test]
fn test_sequence_reports_a_silent_speaker() {
    let mut room = three_speakers();
    room[1].gain_db = -200.0;
    let seq = SweepSequence::new(
        room.iter().map(|s| (s.id.to_string(), s.lfe)).collect(),
        1.0,
        1.0,
        SR,
    );
    let rec = record_sequence(&seq, &room, &seq.signal(-12.0), 0.2, 0.0);
    match analyze_sequence(&rec, &seq) {
        Ok(r) => assert!(
            r.warnings.iter().any(|w| w.contains("FR")),
            "{:?}",
            r.warnings
        ),
        Err(e) => assert!(e.contains("FR"), "{e}"),
    }
}

#[test]
fn test_sequence_rejects_a_short_recording() {
    let seq = SweepSequence::new(vec![("FL".into(), false)], 1.0, 1.0, SR);
    let err = analyze_sequence(&vec![0.0; SR as usize], &seq).unwrap_err();
    assert!(err.contains("shorter"), "{err}");
    let silent = vec![0.0; seq.total_frames as usize];
    assert!(analyze_sequence(&silent, &seq).is_err());
}

#[test]
fn test_camilladsp_export_of_routes() {
    use audio_ninja::dspconfig::routes_to_camilladsp;
    use audio_ninja::router::Route;
    let route = |speaker: &str, channel, trim_db, delay_ms, peq: Vec<PeqBand>| Route {
        speaker_id: speaker.into(),
        sink_id: "cpal:hdmi".into(),
        channel,
        trim_db,
        delay_ms,
        peq,
    };
    let routes = vec![
        route("FR", 1, 0.0, 0.0, vec![]),
        route(
            "FL",
            0,
            -3.0,
            2.5,
            vec![PeqBand {
                freq_hz: 59.9,
                gain_db: -7.5,
                q: 4.32,
            }],
        ),
        Route {
            sink_id: "null".into(),
            ..route("C", 0, -1.0, 0.0, vec![])
        },
    ];
    let yaml = routes_to_camilladsp(&routes, "cpal:hdmi", 2, 48_000);
    let expected = "\
filters:
  FL_eq1:
    type: Biquad
    parameters:
      type: Peaking
      freq: 59.9
      gain: -7.5
      q: 4.32
  FL_trim:
    type: Gain
    parameters:
      gain: -3
      scale: dB
  FL_delay:
    type: Delay
    parameters:
      delay: 2.5
      unit: ms
      subsample: true

pipeline:
  - type: Filter
    description: FL
    channels: [0]
    names:
      - FL_eq1
      - FL_trim
      - FL_delay
";
    assert!(yaml.ends_with(expected), "{yaml}");
    assert!(yaml.contains("samplerate: 48000"));
    assert!(yaml.contains("  capture:\n    type: Stdin\n    channels: 2\n"));
    // FR needs nothing; C is on another sink.
    assert!(!yaml.contains("FR_") && !yaml.contains("C_trim"));
}
