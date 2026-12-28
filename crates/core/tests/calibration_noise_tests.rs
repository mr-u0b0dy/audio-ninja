// SPDX-License-Identifier: Apache-2.0

//! Measuring in a noisy room: steady noise, hums, doors that slam, and
//! speakers that are off. Each test either gets the response right or the
//! right complaint.

use audio_ninja::calibration::*;
use audio_ninja::dsp::{Biquad, PeqBand};

/// Low, to keep the tests quick; the corrections end at 2 kHz.
const SR: u32 = 16_000;
const LATENCY_S: f64 = 0.21;
const NOISE_S: f64 = 2.0;
const LEVEL_DB: f64 = -12.0;

struct Speaker {
    id: &'static str,
    lfe: bool,
    ms: f64,
    gain_db: f64,
    mode: Option<PeqBand>,
    /// Plays nothing much below this.
    from_hz: Option<f32>,
}

const fn speaker(id: &'static str, ms: f64, gain_db: f64) -> Speaker {
    Speaker {
        id,
        lfe: false,
        ms,
        gain_db,
        mode: None,
        from_hz: None,
    }
}

const MODE: PeqBand = PeqBand {
    freq_hz: 60.0,
    gain_db: 9.0,
    q: 5.0,
};

fn room() -> Vec<Speaker> {
    vec![
        Speaker {
            mode: Some(MODE),
            ..speaker("FL", 3.0, 0.0)
        },
        speaker("FR", 5.5, -3.0),
        Speaker {
            lfe: true,
            ..speaker("LFE", 4.0, -5.0)
        },
    ]
}

fn sequence(room: &[Speaker], repeats: usize) -> SweepSequence {
    let ids = room.iter().map(|s| (s.id.to_string(), s.lfe)).collect();
    SweepSequence::new(ids, 1.0, 1.0, SR).repeated(repeats, NOISE_S)
}

/// The speaker's response at the seat, `extra` samples later.
fn response(s: &Speaker, extra: f64) -> Vec<f32> {
    let mut ir = vec![0.0f32; SR as usize / 2];
    let delay = s.ms * SR as f64 / 1000.0 + extra;
    for (i, x) in ir.iter_mut().enumerate() {
        let t = i as f64 - delay;
        if t.abs() < 64.0 {
            let sinc = if t.abs() < 1e-9 {
                1.0
            } else {
                (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t)
            };
            let window = 0.5 * (1.0 + (std::f64::consts::PI * t / 64.0).cos());
            *x = (sinc * window * 10f64.powf(s.gain_db / 20.0)) as f32;
        }
    }
    if let Some(mode) = &s.mode {
        filter(&mut ir, Biquad::peq(mode, SR));
    }
    if let Some(hz) = s.from_hz {
        filter(&mut ir, Biquad::butterworth_high_pass(hz, SR));
        filter(&mut ir, Biquad::butterworth_high_pass(hz, SR));
    }
    ir
}

fn filter(x: &mut [f32], mut f: Biquad) {
    x.iter_mut().for_each(|v| *v = f.process(*v));
}

/// What the microphone hears of the whole sequence, without any noise.
fn record(seq: &SweepSequence, room: &[Speaker], level_db: f64, drift_ppm: f64) -> Vec<f32> {
    let latency = (LATENCY_S * SR as f64) as usize;
    let signal = seq.signal(level_db);
    let mut rec = vec![0.0f32; seq.total_frames as usize + latency + SR as usize];
    for (step, &start) in seq.starts.iter().enumerate() {
        let late = start as f64 * drift_ppm * 1e-6;
        let ir = response(&room[seq.step_speaker(step)], late.fract());
        let at = start as usize + latency + late as usize;
        for (r, h) in rec[at..].iter_mut().zip(convolve(&signal, &ir)) {
            *r += h;
        }
    }
    rec
}

/// White noise from −`peak` to `peak`.
fn noise(len: usize, peak: f32, mut seed: u32) -> Vec<f32> {
    (0..len)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0) * peak
        })
        .collect()
}

/// A fan: noise that is strong below `hz` and gone above.
fn fan(len: usize, peak: f32, hz: f32) -> Vec<f32> {
    let mut n = noise(len, peak, 77);
    for _ in 0..3 {
        filter(&mut n, Biquad::butterworth_low_pass(hz, SR));
    }
    n
}

fn add(rec: &mut [f32], at: usize, sound: &[f32]) {
    for (r, n) in rec[at..].iter_mut().zip(sound) {
        *r += n;
    }
}

/// A door slams `after_s` into step `step`.
fn slam(rec: &mut [f32], seq: &SweepSequence, step: usize, after_s: f64) {
    let mut bang = noise(SR as usize / 4, 1.0, 4711 + step as u32);
    for (i, x) in bang.iter_mut().enumerate() {
        *x *= (-(i as f32) / (0.04 * SR as f32)).exp();
    }
    filter(&mut bang, Biquad::butterworth_low_pass(400.0, SR));
    let peak = bang.iter().fold(0.0f32, |p, x| p.max(x.abs()));
    bang.iter_mut().for_each(|x| *x *= 0.8 / peak);
    let at = seq.starts[step] as f64 + (LATENCY_S + after_s) * SR as f64;
    add(rec, at as usize, &bang);
}

fn complaint(rec: &[f32], seq: &SweepSequence) -> String {
    match analyze_sequence(rec, seq) {
        Ok(r) => panic!("no complaint: {:?}, {:?}", r.bands, r.sweeps_used),
        Err(e) => e,
    }
}

/// The corrections are those of the quiet room.
fn assert_right(result: &SequenceAnalysis, room: &[Speaker]) {
    let solution = solve_room(&result.measurements, SR);
    let latest = room.iter().map(|s| s.ms).fold(0.0, f64::max);
    let quietest = room.iter().map(|s| s.gain_db).fold(0.0, f64::min);
    for (s, c) in room.iter().zip(&solution) {
        let delay = latest - s.ms;
        assert!(
            (c.delay_ms as f64 - delay).abs() < 0.05,
            "{}: delay {} ms, expected {delay}",
            s.id,
            c.delay_ms
        );
        let trim = quietest - s.gain_db;
        assert!(
            (c.trim_db as f64 - trim).abs() < 0.7,
            "{}: trim {} dB, expected {trim}",
            s.id,
            c.trim_db
        );
        match &s.mode {
            Some(_) => {
                assert_eq!(c.peq.len(), 1, "{}: {:?}", s.id, c.peq);
                assert!((54.0..66.0).contains(&c.peq[0].freq_hz), "{:?}", c.peq);
                assert!((-10.5..-6.0).contains(&c.peq[0].gain_db), "{:?}", c.peq);
            }
            None => assert!(c.peq.is_empty(), "{}: {:?}", s.id, c.peq),
        }
    }
}

#[test]
fn test_sequence_listens_before_each_speaker_and_repeats_its_sweep() {
    let seq = sequence(&room()[..2], 3);
    let second = |s: f64| (s * SR as f64) as u64;
    // 2 s of quiet, three sweeps with a second of decay each; twice, and
    // the first speaker once more.
    let expect: Vec<u64> = [2.0, 4.0, 6.0, 10.0, 12.0, 14.0, 16.0].map(second).to_vec();
    assert_eq!(seq.starts, expect);
    assert_eq!(seq.total_frames, second(18.0));
    let of: Vec<usize> = (0..7).map(|i| seq.step_speaker(i)).collect();
    assert_eq!(of, [0, 0, 0, 1, 1, 1, 0]);

    for (at, stage) in [
        (0.0, Stage::Noise { speaker: 0 }),
        (
            2.0,
            Stage::Sweep {
                speaker: 0,
                repeat: 0,
            },
        ),
        (
            7.9,
            Stage::Sweep {
                speaker: 0,
                repeat: 2,
            },
        ),
        (8.0, Stage::Noise { speaker: 1 }),
        (
            12.5,
            Stage::Sweep {
                speaker: 1,
                repeat: 1,
            },
        ),
        (17.0, Stage::Check),
    ] {
        assert_eq!(seq.stage_at(second(at)), Some(stage), "at {at} s");
    }
    assert_eq!(seq.stage_at(second(18.0)), None);
}

#[test]
fn test_quiet_room_uses_every_sweep_and_finds_the_drift() {
    let room = room();
    let seq = sequence(&room, 3);
    let mut rec = record(&seq, &room, LEVEL_DB, 100.0);
    let hiss = noise(rec.len(), 1e-4, 1);
    add(&mut rec, 0, &hiss);
    let result = analyze_sequence(&rec, &seq).unwrap();
    assert_right(&result, &room);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    assert_eq!(result.sweeps_used, [3, 3, 3]);
    assert!(
        (result.drift_ppm - 100.0).abs() < 1.0,
        "{}",
        result.drift_ppm
    );
    for bands in &result.bands {
        assert!(!bands.is_empty());
        for b in bands {
            assert!(b.snr_db > 30.0, "{b:?}");
        }
    }
}

#[test]
fn test_steady_noise_is_averaged_out() {
    let room = room();
    let seq = sequence(&room, 3);
    let clean = record(&seq, &room, LEVEL_DB, 0.0);
    let mut rec = clean.clone();
    let hiss = noise(rec.len(), 0.045, 2);
    add(&mut rec, 0, &hiss);
    let result = analyze_sequence(&rec, &seq).unwrap();
    assert_right(&result, &room);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);

    // Three sweeps stand 10·log10(3) = 4.8 dB better than one.
    let once = sequence(&room, 1);
    let mut rec = record(&once, &room, LEVEL_DB, 0.0);
    let hiss = noise(rec.len(), 0.045, 2);
    add(&mut rec, 0, &hiss);
    let single = analyze_sequence(&rec, &once).unwrap();
    let mid = |r: &SequenceAnalysis| {
        let b = r.bands[0].iter().find(|b| b.from_hz == 500.0).unwrap();
        b.snr_db
    };
    let gained = mid(&result) - mid(&single);
    assert!((3.0..7.0).contains(&gained), "gained {gained} dB");
}

#[test]
fn test_a_slammed_door_costs_one_sweep() {
    let room = room();
    let seq = sequence(&room, 3);
    let mut rec = record(&seq, &room, LEVEL_DB, 50.0);
    let hiss = noise(rec.len(), 1e-3, 3);
    add(&mut rec, 0, &hiss);
    // In the first speaker's first sweep, on which the search for the
    // recording's start relies too, and in the second's last.
    slam(&mut rec, &seq, 0, 0.3);
    slam(&mut rec, &seq, 5, 0.2);
    let result = analyze_sequence(&rec, &seq).unwrap();
    assert_right(&result, &room);
    assert_eq!(result.sweeps_used, [2, 2, 3]);
    assert!((result.drift_ppm - 50.0).abs() < 2.0);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
}

#[test]
fn test_a_slam_while_listening_does_not_count_as_a_noisy_room() {
    let room = room();
    let seq = sequence(&room, 3);
    let mut rec = record(&seq, &room, LEVEL_DB, 0.0);
    slam(&mut rec, &seq, 3, -1.2);
    let result = analyze_sequence(&rec, &seq).unwrap();
    assert_right(&result, &room);
    assert_eq!(result.sweeps_used, [3, 3, 3]);
}

#[test]
fn test_a_slam_in_the_last_check_is_reported_and_ignored() {
    let room = room();
    let seq = sequence(&room, 3);
    let mut rec = record(&seq, &room, LEVEL_DB, 100.0);
    slam(&mut rec, &seq, 9, 0.3);
    let result = analyze_sequence(&rec, &seq).unwrap();
    assert_right(&result, &room);
    assert!((result.drift_ppm - 100.0).abs() < 2.0);
    assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
    assert!(result.warnings[0].contains("microphone move"));
}

#[test]
fn test_a_fan_stops_the_measurement_and_a_louder_sweep_gets_past_it() {
    let room = room();
    let seq = sequence(&room, 3);
    let len = record(&seq, &room, LEVEL_DB, 0.0).len();
    let fan = fan(len, 0.75, 110.0);
    let mut rec = record(&seq, &room, LEVEL_DB - 12.0, 0.0);
    add(&mut rec, 0, &fan);
    let err = complaint(&rec, &seq);
    assert_eq!(
        err,
        "too noisy below 200 Hz. Is a fan or dishwasher running?"
    );

    let mut rec = record(&seq, &room, LEVEL_DB + 9.0, 0.0);
    add(&mut rec, 0, &fan);
    let result = analyze_sequence(&rec, &seq).unwrap();
    assert_right(&result, &room);
}

#[test]
fn test_a_fan_that_starts_after_the_quiet_is_noticed() {
    let room = room();
    let seq = sequence(&room, 3);
    let mut rec = record(&seq, &room, LEVEL_DB - 12.0, 0.0);
    let on = seq.starts[0] as usize + SR as usize / 3;
    let fan = fan(rec.len() - on, 0.75, 110.0);
    add(&mut rec, on, &fan);
    let err = complaint(&rec, &seq);
    assert!(err.starts_with("noises came and went"), "{err}");
}

#[test]
fn test_slams_in_two_of_three_sweeps_are_not_averaged() {
    let room = room();
    let seq = sequence(&room, 3);
    let mut rec = record(&seq, &room, LEVEL_DB, 0.0);
    slam(&mut rec, &seq, 3, 0.3);
    slam(&mut rec, &seq, 4, 0.35);
    let err = complaint(&rec, &seq);
    assert_eq!(
        err,
        "noises came and went while speaker FR played. Keep the room quiet and measure again"
    );
}

#[test]
fn test_a_small_speaker_is_not_too_noisy_where_it_plays_nothing() {
    // It is silent in the deep bass, where the room rumbles a little.
    let room = [
        Speaker {
            from_hz: Some(150.0),
            ..speaker("FL", 3.0, 0.0)
        },
        speaker("FR", 5.5, -3.0),
    ];
    let seq = sequence(&room, 3);
    let mut rec = record(&seq, &room, LEVEL_DB, 0.0);
    let rumble = fan(rec.len(), 0.5, 60.0);
    add(&mut rec, 0, &rumble);
    let result = analyze_sequence(&rec, &seq).unwrap();
    let solution = solve_room(&result.measurements, SR);
    assert!(solution.iter().all(|c| c.peq.is_empty()), "{solution:?}");
}

#[test]
fn test_a_speaker_that_is_off_stops_the_measurement() {
    for off in 0..2 {
        let mut room = room();
        room[off].gain_db = -200.0;
        let seq = sequence(&room, 3);
        let mut rec = record(&seq, &room, LEVEL_DB, 0.0);
        let hiss = noise(rec.len(), 1e-3, 5);
        add(&mut rec, 0, &hiss);
        let err = complaint(&rec, &seq);
        assert_eq!(
            err,
            format!(
                "speaker {} is barely above the noise. Is it on and connected, or is something \
                 loud running?",
                room[off].id
            )
        );
    }
}

/// The run doesn't have to play every speaker to learn that it is too noisy.
#[test]
fn test_speakers_are_analysed_as_soon_as_they_are_recorded() {
    let room = room();
    let seq = sequence(&room, 3);
    let rec = record(&seq, &room, LEVEL_DB, 0.0);
    let after = |step: usize, s: f64| (seq.starts[step] as f64 + s * SR as f64) as usize;

    let mut analyzer = SequenceAnalyzer::new(seq.clone());
    analyzer.advance(&rec[..after(2, 1.0)]).unwrap();
    assert_eq!(analyzer.speakers_done(), 0, "its decay is still missing");
    analyzer.advance(&rec[..after(2, 2.5)]).unwrap();
    assert_eq!(analyzer.speakers_done(), 1);
    analyzer.advance(&rec[..after(8, 2.5)]).unwrap();
    assert_eq!(analyzer.speakers_done(), 3);
    assert_right(&analyzer.finish(&rec).unwrap(), &room);

    let mut noisy = record(&seq, &room, LEVEL_DB - 12.0, 0.0);
    let fan = fan(noisy.len(), 0.75, 110.0);
    add(&mut noisy, 0, &fan);
    let mut analyzer = SequenceAnalyzer::new(seq.clone());
    let err = analyzer.advance(&noisy[..after(2, 2.5)]).unwrap_err();
    assert!(matches!(err, MeasureError::TooNoisy { .. }), "{err}");
    assert!(err.louder_helps());
}
