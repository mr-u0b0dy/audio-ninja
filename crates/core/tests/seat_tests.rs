// SPDX-License-Identifier: Apache-2.0

//! A seat other than the main one: geometry, and changes while playing.

use audio_ninja::bass::BedSpeaker;
use audio_ninja::placement::SPEED_OF_SOUND_M_S;
use audio_ninja::seat::{changes, seen_from, Seat, SeatPlan, SeatStage, MAX_AWAY_M, MAX_CUT_DB};
use audio_ninja::spatial::PositionMap;
use audio_ninja::{AudioBlock, SpeakerDescriptor, SpeakerLayout};

const RATE: u32 = 48_000;

fn seat(right_m: f32, front_m: f32) -> Seat {
    Seat { right_m, front_m }
}

/// A preset with speakers at real distances, no two alike.
fn room(preset: &str) -> Vec<SpeakerDescriptor> {
    let mut speakers = SpeakerLayout::from_preset(preset).unwrap().speakers;
    for (i, s) in speakers.iter_mut().enumerate() {
        s.distance = 2.0 + 0.17 * i as f32;
    }
    speakers
}

fn bed(speakers: &[SpeakerDescriptor]) -> Vec<BedSpeaker> {
    speakers
        .iter()
        .enumerate()
        .map(|(channel, s)| BedSpeaker {
            speaker: s.clone(),
            channel,
            plays: true,
        })
        .collect()
}

fn plan(seat: Seat, speakers: &[SpeakerDescriptor]) -> SeatPlan {
    SeatPlan::new(seat, &bed(speakers), speakers.len(), RATE)
}

/// Worked out apart from the code under test: from the seat to the speaker.
fn distance(from: Seat, s: &SpeakerDescriptor) -> f64 {
    let (az, el) = (
        (s.azimuth as f64).to_radians(),
        (s.elevation as f64).to_radians(),
    );
    let r = s.distance as f64;
    let x = r * el.cos() * az.sin() - from.right_m as f64;
    let y = r * el.cos() * az.cos() - from.front_m as f64;
    (x * x + y * y + (r * el.sin()).powi(2)).sqrt()
}

const SEATS: [(f32, f32); 6] = [
    (-1.0, 0.0),
    (0.9, 0.1),
    (0.0, -1.2),
    (0.0, 0.8),
    (-1.3, -0.7),
    (0.35, 0.0),
];

#[test]
fn test_a_calibrated_room_is_calibrated_at_every_seat() {
    for preset in ["stereo", "2.1", "5.1", "7.1.4"] {
        let speakers = room(preset);
        let far = speakers
            .iter()
            .map(|s| s.distance as f64)
            .fold(0.0, f64::max);
        for (x, y) in SEATS {
            let at = seat(x, y);
            let changed = changes(at, &speakers);
            let mut arrivals = Vec::new();
            let mut levels = Vec::new();
            for (s, c) in speakers.iter().zip(&changed) {
                assert_eq!(s.id, c.speaker_id);
                let d = distance(at, s);
                assert!((d - c.distance_m as f64).abs() < 1e-3);
                // What a calibration at the main seat gives the speaker.
                let own_ms = (far - s.distance as f64) / SPEED_OF_SOUND_M_S * 1000.0;
                let own_db = 20.0 * (s.distance as f64 / far).log10();
                assert!(
                    c.delay_ms >= 0.0 && c.gain_db <= 0.0,
                    "{preset} {x} {y}: {c:?}"
                );
                arrivals.push(d / SPEED_OF_SOUND_M_S * 1000.0 + own_ms + c.delay_ms as f64);
                if !s.is_subwoofer() {
                    levels.push(-20.0 * d.log10() + own_db + c.gain_db as f64);
                }
            }
            let spread = |v: &[f64]| {
                v.iter().copied().fold(f64::MIN, f64::max)
                    - v.iter().copied().fold(f64::MAX, f64::min)
            };
            assert!(
                spread(&arrivals) < 0.001,
                "{preset} {x} {y}: {arrivals:?} ms"
            );
            assert!(spread(&levels) < 0.01, "{preset} {x} {y}: {levels:?} dB");
            // One speaker waits for nobody, and no one is louder than before.
            assert!(changed.iter().any(|c| c.delay_ms == 0.0));
            assert!(changed.iter().any(|c| c.gain_db == 0.0));
        }
    }
}

#[test]
fn test_numbers_worked_out_by_hand() {
    // Two speakers 2 m ahead, 1.5 m to either side: 2.5 m from the middle.
    let corner = 1.5f32.atan2(2.0).to_degrees();
    let speakers = [
        SpeakerDescriptor::new("L".to_string(), -corner, 0.0, 2.5),
        SpeakerDescriptor::new("R".to_string(), corner, 0.0, 2.5),
    ];
    // Right in front of the left one: 2 m, and √13 m to the other.
    let c = changes(seat(-1.5, 0.0), &speakers);
    assert!((c[0].distance_m - 2.0).abs() < 1e-4);
    assert!((c[1].distance_m - 3.6056).abs() < 1e-3);
    assert!((c[0].delay_ms - 4.681).abs() < 0.001, "{c:?}");
    assert!((c[0].gain_db + 5.119).abs() < 0.001, "{c:?}");
    assert_eq!((c[1].delay_ms, c[1].gain_db), (0.0, 0.0));
}

#[test]
fn test_subwoofers_wait_but_keep_their_level() {
    let speakers = room("5.1");
    let c = changes(seat(-1.0, 0.0), &speakers);
    let sub = speakers.iter().position(|s| s.is_subwoofer()).unwrap();
    // Next to a speaker that neither gained nor lost any distance.
    let lost = |i: usize| {
        20.0 * (distance(seat(-1.0, 0.0), &speakers[i]) / speakers[i].distance as f64).log10()
    };
    let weakest = (0..speakers.len()).map(lost).fold(0.0, f64::max);
    assert!((c[sub].gain_db as f64 + weakest).abs() < 0.01);
    assert!(c[sub].delay_ms > 0.0);
}

#[test]
fn test_a_seat_beside_a_speaker_does_not_silence_it() {
    let speakers = room("5.1");
    let left = speakers.iter().find(|s| s.id == "SL").unwrap();
    let at = seat(
        left.distance * left.azimuth.to_radians().sin(),
        left.distance * left.azimuth.to_radians().cos(),
    );
    let c = changes(at, &speakers);
    let close = c.iter().find(|c| c.speaker_id == "SL").unwrap();
    assert_eq!(close.gain_db, -MAX_CUT_DB);
    assert!(c
        .iter()
        .all(|c| c.delay_ms.is_finite() && c.gain_db.is_finite()));
}

#[test]
fn test_seats_far_away_are_refused() {
    assert!(seat(3.0, -4.0).validate().is_ok());
    assert!(seat(MAX_AWAY_M, 1.0).validate().is_err());
    assert!(seat(f32::NAN, 0.0).validate().is_err());
    assert!(Seat::MAIN.is_main() && seat(0.001, 0.0).is_main());
    assert!(!seat(0.05, 0.0).is_main());
}

#[test]
fn test_the_front_stays_in_front() {
    let speakers = room("5.1");
    for (x, y) in SEATS {
        let seen = seen_from(seat(x, y), &speakers);
        let of = |id: &str| seen.iter().find(|s| s.id == id).unwrap();
        // The listener faces the picture, so the centre is ahead.
        assert!(of("C").azimuth.abs() < 8.0, "{x} {y}: {}", of("C").azimuth);
        assert!(of("FL").azimuth < -10.0 && of("FR").azimuth > 10.0);
    }
    let here = seen_from(Seat::MAIN, &speakers);
    for (a, b) in here.iter().zip(&speakers) {
        assert!((a.azimuth - b.azimuth).abs() < 0.01 && (a.distance - b.distance).abs() < 0.001);
    }
}

/// Where a channel is heard from, as the direction of its energy.
fn heard_at(gains: &[(f32, f32)]) -> f32 {
    let (x, y) = gains.iter().fold((0.0, 0.0), |(x, y), (azimuth, g)| {
        let a = azimuth.to_radians();
        (x + g * g * a.sin(), y + g * g * a.cos())
    });
    x.atan2(y).to_degrees()
}

fn apart(a: f32, b: f32) -> f32 {
    audio_ninja::layout::wrap_azimuth(a - b).abs()
}

#[test]
fn test_surrounds_stay_where_they_were_around_the_listener() {
    // Two surrounds can do less than the speakers of a larger room.
    for (preset, left) in [("5.1", 0.8), ("7.1", 0.6), ("7.1.4", 0.6)] {
        let speakers = room(preset);
        let wires: Vec<usize> = (0..speakers.len()).collect();
        let (mut before, mut after) = (0.0f32, 0.0f32);
        for (x, y) in SEATS {
            let seen = seen_from(seat(x, y), &speakers);
            let map = PositionMap::for_seat(&speakers, &seen, &wires, speakers.len());
            for (i, s) in speakers.iter().enumerate() {
                let gains: Vec<(f32, f32)> = (0..speakers.len())
                    .map(|o| (seen[o].azimuth, map.gain(i, o)))
                    .filter(|(_, g)| *g > 0.0)
                    .collect();
                let energy: f32 = gains.iter().map(|(_, g)| g * g).sum();
                assert!((energy - 1.0).abs() < 1e-4, "{preset} {}: {energy}", s.id);
                if s.is_subwoofer() || s.azimuth.abs() <= 75.0 && s.elevation < 15.0 {
                    assert_eq!(map.gain(i, i), 1.0, "{preset}: {} plays its own", s.id);
                    continue;
                }
                let error = apart(heard_at(&gains), s.azimuth);
                let untouched = apart(seen[i].azimuth, s.azimuth);
                assert!(
                    error <= untouched.max(30.0) + 0.1,
                    "{preset} {x} {y} {}: {error} {untouched}",
                    s.id
                );
                before += untouched;
                after += error;
            }
        }
        println!("{preset}: {before:.0} degrees off, {after:.0} after panning");
        assert!(
            after < left * before,
            "{preset}: {before} to {after} degrees"
        );
    }
}

/// Blocks of a low and a high tone, in step on every channel.
struct Tone {
    frame: usize,
    channels: usize,
}

impl Tone {
    fn at(frame: usize) -> f32 {
        let t = frame as f32 / RATE as f32;
        0.5 * (std::f32::consts::TAU * 110.0 * t).sin()
            + 0.2 * (std::f32::consts::TAU * 997.0 * t).sin()
    }

    fn next(&mut self, frames: usize) -> AudioBlock {
        let ch: Vec<f32> = (self.frame..self.frame + frames).map(Self::at).collect();
        self.frame += frames;
        AudioBlock {
            sample_rate: RATE,
            channels: vec![ch; self.channels],
        }
    }
}

fn through(stage: &mut SeatStage, block: &AudioBlock) -> AudioBlock {
    let mut out = stage.place(block).clone();
    stage.align(&mut out);
    out
}

/// The largest step between two samples, and between two such steps.
fn roughness(signal: &[f32]) -> (f32, f32) {
    let steps: Vec<f32> = signal.windows(2).map(|w| w[1] - w[0]).collect();
    let largest = |v: &mut dyn Iterator<Item = f32>| v.fold(0.0f32, |m, x| m.max(x.abs()));
    (
        largest(&mut steps.iter().copied()),
        largest(&mut steps.windows(2).map(|w| w[1] - w[0])),
    )
}

#[test]
fn test_the_main_seat_changes_nothing() {
    let speakers = room("7.1.4");
    let mut stage = SeatStage::default();
    stage.set(Some(plan(Seat::MAIN, &speakers)), false);
    assert!(stage.is_idle());
    let mut tone = Tone {
        frame: 0,
        channels: speakers.len(),
    };
    for _ in 0..4 {
        let block = tone.next(1024);
        assert_eq!(through(&mut stage, &block).channels, block.channels);
    }
}

#[test]
fn test_delays_and_levels_reach_the_speakers() {
    let speakers = room("stereo");
    let at = seat(-1.0, 0.0);
    let expected = changes(at, &speakers);
    let mut stage = SeatStage::default();
    stage.set(Some(plan(at, &speakers)), false);
    let mut tone = Tone {
        frame: 0,
        channels: 2,
    };
    let mut played = vec![Vec::new(); 2];
    for frames in [1024, 700, 1024, 33, 2048] {
        let out = through(&mut stage, &tone.next(frames));
        for (p, c) in played.iter_mut().zip(&out.channels) {
            p.extend_from_slice(c);
        }
    }
    for (p, c) in played.iter().zip(&expected) {
        let delay = (c.delay_ms * RATE as f32 / 1000.0).round() as usize;
        let gain = 10f32.powf(c.gain_db / 20.0);
        for (i, x) in p.iter().enumerate() {
            let want = i.checked_sub(delay).map_or(0.0, |f| gain * Tone::at(f));
            assert!((x - want).abs() < 1e-5, "{} at {i}", c.speaker_id);
        }
    }
}

#[test]
fn test_changing_seats_while_playing_does_not_click() {
    let speakers = room("7.1.4");
    let mut stage = SeatStage::default();
    stage.set(Some(plan(Seat::MAIN, &speakers)), false);
    let mut tone = Tone {
        frame: 0,
        channels: speakers.len(),
    };
    // From the main seat, on while a change is still under way, and back.
    let moves = [
        (5, seat(-1.3, -0.7)),
        (20, seat(0.9, 0.1)),
        (21, seat(0.0, -1.2)),
        (22, seat(-6.0, 5.0)),
        (40, Seat::MAIN),
        (60, seat(0.35, 0.0)),
    ];
    let mut played = vec![Vec::new(); speakers.len()];
    for n in 0..80 {
        if let Some((_, to)) = moves.iter().find(|(at, _)| *at == n) {
            stage.set(Some(plan(*to, &speakers)), true);
        }
        let out = through(&mut stage, &tone.next(1024));
        for (p, c) in played.iter_mut().zip(&out.channels) {
            p.extend_from_slice(c);
        }
        if n == 59 {
            assert!(stage.is_idle(), "back at the main seat");
        }
    }
    // Surrounds may come together on one speaker, and are then as much louder.
    let wires: Vec<usize> = (0..speakers.len()).collect();
    let (step, bend) = roughness(&(0..RATE as usize).map(Tone::at).collect::<Vec<_>>());
    for (o, (p, s)) in played.iter().zip(&speakers).enumerate() {
        let loudest = moves.iter().map(|(_, to)| {
            let seen = seen_from(*to, &speakers);
            let map = PositionMap::for_seat(&speakers, &seen, &wires, wires.len());
            wires.iter().map(|i| map.gain(*i, o)).sum::<f32>()
        });
        let most = 1.05 * loudest.fold(1.0, f32::max);
        let (a, b) = roughness(p);
        assert!(
            a < most * step,
            "{}: a step of {a}, the tone has {step}",
            s.id
        );
        assert!(
            b < most * bend,
            "{}: a bend of {b}, the tone has {bend}",
            s.id
        );
    }
}

#[test]
fn test_other_channels_or_speakers_do_not_interrupt_the_rest() {
    let speakers = room("2.1");
    let at = seat(-1.0, 0.3);
    let mut stage = SeatStage::default();
    stage.set(Some(plan(at, &speakers)), false);
    let mut tone = Tone {
        frame: 0,
        channels: 4,
    };
    let mut played = Vec::new();
    let mut expected = Vec::new();
    let front = changes(at, &speakers)[0].clone();
    let delay = (front.delay_ms * RATE as f32 / 1000.0).round() as usize;
    for n in 0..20 {
        // The bed gets another order, as when a stereo zone joins.
        let first = usize::from(n >= 10);
        if n == 10 {
            let mut wired = bed(&speakers);
            wired.iter_mut().for_each(|s| s.channel += 1);
            stage.set(Some(SeatPlan::new(at, &wired, 4, RATE)), false);
        }
        let out = through(&mut stage, &tone.next(1024));
        played.extend_from_slice(&out.channels[first]);
        let gain = 10f32.powf(front.gain_db / 20.0);
        let frames = n * 1024..(n + 1) * 1024;
        expected.extend(
            frames.map(|f: usize| f.checked_sub(delay).map_or(0.0, |f| gain * Tone::at(f))),
        );
    }
    for (i, (a, b)) in played.iter().zip(&expected).enumerate() {
        assert!((a - b).abs() < 1e-5, "at {i}: {a} {b}");
    }
}

#[test]
fn test_after_a_seek_nothing_old_is_played() {
    let speakers = room("stereo");
    let mut stage = SeatStage::default();
    stage.set(Some(plan(seat(-1.0, 0.0), &speakers)), false);
    let mut tone = Tone {
        frame: 0,
        channels: 2,
    };
    through(&mut stage, &tone.next(4096));
    stage.set(Some(plan(seat(1.0, 0.0), &speakers)), true);
    stage.reset();
    let silence = AudioBlock::silence(2, 1024, RATE);
    assert!(through(&mut stage, &silence)
        .channels
        .iter()
        .flatten()
        .all(|x| *x == 0.0));
}
