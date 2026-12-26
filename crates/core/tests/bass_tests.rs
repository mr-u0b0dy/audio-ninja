// SPDX-License-Identifier: Apache-2.0

//! Bass management: crossovers, LFE gain, sharing between subwoofers, rooms
//! without one, and changes while playing. Everything is computed, nothing
//! is measured on speakers.

use audio_ninja::bass::{
    BassManager, BassPlan, BassSettings, BassStage, BedSpeaker, SpeakerBass, SpeakerSize,
};
use audio_ninja::layout::Label;
use audio_ninja::spatial::{labels_for_count, PositionMap, Spread};
use audio_ninja::{AudioBlock, SpeakerDescriptor, SpeakerKind, SpeakerLayout};

const RATE: u32 = 48_000;
const BLOCK: usize = 1024;

fn preset(name: &str) -> Vec<SpeakerDescriptor> {
    SpeakerLayout::from_preset(name).unwrap().speakers
}

/// 5.1 without its subwoofer.
fn five() -> Vec<SpeakerDescriptor> {
    let mut room = preset("5.1");
    room.retain(|s| !s.is_subwoofer());
    room
}

/// Every speaker plays, on the channel of its place in the layout.
fn bed(room: &[SpeakerDescriptor]) -> Vec<BedSpeaker> {
    room.iter()
        .enumerate()
        .map(|(channel, s)| BedSpeaker {
            speaker: s.clone(),
            channel,
            plays: true,
        })
        .collect()
}

fn settings(lfe_gain_db: f32, small: &[(&str, f32)]) -> BassSettings {
    BassSettings {
        lfe_gain_db,
        speakers: small
            .iter()
            .map(|(id, hz)| SpeakerBass {
                speaker_id: id.to_string(),
                size: SpeakerSize::Small,
                crossover_hz: *hz,
            })
            .collect(),
    }
}

fn index(room: &[SpeakerDescriptor], id: &str) -> usize {
    room.iter().position(|s| s.id == id).unwrap()
}

/// `input` through `plan` in engine-sized blocks.
fn run(plan: &BassPlan, input: &[Vec<f32>], rate: u32) -> Vec<Vec<f32>> {
    let mut m = BassManager::new(plan.clone());
    let frames = input[0].len();
    let mut out = vec![Vec::with_capacity(frames); input.len()];
    for from in (0..frames).step_by(BLOCK) {
        let to = (from + BLOCK).min(frames);
        let mut b = AudioBlock {
            sample_rate: rate,
            channels: input.iter().map(|c| c[from..to].to_vec()).collect(),
        };
        m.process(&mut b);
        for (o, c) in out.iter_mut().zip(&b.channels) {
            o.extend_from_slice(c);
        }
    }
    out
}

fn sine(hz: f32, amp: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| amp * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin())
        .collect()
}

fn silence(channels: usize, frames: usize) -> Vec<Vec<f32>> {
    vec![vec![0.0; frames]; channels]
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn db(ratio: f32) -> f32 {
    20.0 * ratio.log10()
}

/// Gain of an impulse response at `hz`, in dB.
fn response_db(ir: &[f32], hz: f64, rate: u32) -> f64 {
    let w = std::f64::consts::TAU * hz / rate as f64;
    let (re, im) = ir.iter().enumerate().fold((0.0, 0.0), |(re, im), (n, &x)| {
        let a = w * n as f64;
        (re + x as f64 * a.cos(), im - x as f64 * a.sin())
    });
    10.0 * (re * re + im * im).log10()
}

// ===== Crossover =====

#[test]
fn test_crossover_sums_flat() {
    let room = preset("2.1");
    let (fl, sub) = (index(&room, "FL"), index(&room, "LFE"));
    for rate in [44_100, 48_000, 192_000] {
        for hz in [40.0, 80.0, 120.0, 250.0] {
            let plan = BassPlan::new(&settings(10.0, &[("FL", hz)]), &bed(&room), None, rate);
            let mut input = silence(room.len(), rate as usize);
            input[fl][0] = 0.5;
            let out = run(&plan, &input, rate);
            let main: Vec<f32> = out[fl].iter().map(|x| 2.0 * x).collect();
            let low: Vec<f32> = out[sub].iter().map(|x| 2.0 * x).collect();
            let sum: Vec<f32> = main.iter().zip(&low).map(|(a, b)| a + b).collect();
            let f = hz as f64;
            for at in [20.0, 0.5 * f, f, 1.5 * f, 1000.0, 10_000.0] {
                let g = response_db(&sum, at, rate);
                assert!(g.abs() < 0.05, "{hz} Hz crossover: {g:.3} dB at {at} Hz");
            }
            // Linkwitz-Riley: both halves are 6 dB down where they cross ...
            for half in [&main, &low] {
                let g = response_db(half, f, rate);
                assert!((g + 6.02).abs() < 0.1, "{g:.2} dB at the crossover");
            }
            // ... and fall by 24 dB an octave.
            let (up, down) = (4.0 * f, 0.25 * f);
            assert!(response_db(&low, up, rate) < -45.0);
            assert!(response_db(&main, down, rate) < -45.0);
        }
    }
}

#[test]
fn test_large_speakers_are_not_touched() {
    let room = preset("5.1");
    let plan = BassPlan::new(&settings(10.0, &[("SL", 80.0)]), &bed(&room), None, RATE);
    let input: Vec<Vec<f32>> = (0..room.len())
        .map(|i| sine(40.0 + 100.0 * i as f32, 0.2, 4096))
        .collect();
    let out = run(&plan, &input, RATE);
    for id in ["FL", "FR", "C", "SR"] {
        let i = index(&room, id);
        assert_eq!(out[i], input[i], "{id}");
    }
    assert_ne!(out[index(&room, "SL")], input[index(&room, "SL")]);
}

/// The bass of all small speakers together, whatever their crossovers.
#[test]
fn test_bass_of_every_small_speaker_reaches_the_subwoofer() {
    let room = preset("5.1");
    let small = [("FL", 80.0), ("FR", 80.0), ("SL", 120.0), ("SR", 120.0)];
    let plan = BassPlan::new(&settings(10.0, &small), &bed(&room), None, RATE);
    let mut input = silence(room.len(), RATE as usize);
    for (id, _) in small {
        input[index(&room, id)] = sine(20.0, 0.05, RATE as usize);
    }
    let out = run(&plan, &input, RATE);
    let sub = peak(&out[index(&room, "LFE")][RATE as usize / 2..]);
    assert!((sub - 0.2).abs() < 0.002, "{sub}");
}

// ===== LFE =====

#[test]
fn test_lfe_gain() {
    let room = preset("5.1");
    let lfe = index(&room, "LFE");
    let mut input = silence(room.len(), 9600);
    input[lfe] = sine(50.0, 0.1, 9600);
    for gain in [10.0, 0.0, -6.0] {
        let plan = BassPlan::new(&settings(gain, &[]), &bed(&room), None, RATE);
        let out = run(&plan, &input, RATE);
        let got = db(peak(&out[lfe]) / 0.1);
        assert!((got - gain).abs() < 0.01, "{got} dB, not {gain}");
    }
    assert_eq!(BassSettings::default().lfe_gain_db, 10.0);
}

/// Up to four subwoofers, straight from a 5.1 file: together they play as
/// loud as one, whichever of them play.
#[test]
fn test_subwoofers_share_the_bass() {
    let content = labels_for_count(6).unwrap();
    for subs in 1..=4u8 {
        let mut room = five();
        for n in 1..=subs {
            let mut s = SpeakerDescriptor::new(format!("sub{n}"), 0.0, 0.0, 1.0);
            // Labels are optional.
            s.label = (n % 2 == 1).then(|| Label::Lfe(n).to_string());
            s.kind = SpeakerKind::Subwoofer;
            room.push(s);
        }
        let map = PositionMap::new(&content, &room, Spread::Front);
        let frames = RATE as usize;
        // The LFE at twice its level, or the bass of the small front left.
        for (channel, want) in [(3, 0.1), (0, 0.05)] {
            let mut file = AudioBlock::silence(6, frames, RATE);
            file.channels[channel] = sine(20.0, 0.05, frames);
            let mut placed = AudioBlock::silence(0, 0, RATE);
            map.process(&file, &mut placed);
            for playing in 1..=usize::from(subs) {
                let mut speakers = bed(&room);
                for s in &mut speakers[5 + playing..] {
                    s.plays = false;
                }
                let s = settings(6.0206, &[("FL", 80.0)]);
                let plan = BassPlan::new(&s, &speakers, None, RATE);
                let out = run(&plan, &placed.channels, RATE);
                let levels: Vec<f32> = out[5..].iter().map(|c| peak(&c[frames / 2..])).collect();
                for (i, l) in levels.iter().enumerate() {
                    let want = if i < playing {
                        want / playing as f32
                    } else {
                        0.0
                    };
                    assert!((l - want).abs() < 1e-3, "{subs}/{playing}: {levels:?}");
                }
            }
        }
    }
}

/// Content with two LFE channels plays each on its own subwoofer.
#[test]
fn test_two_lfes_stay_apart() {
    let room = preset("22.2");
    let (a, b) = (index(&room, "LFE"), index(&room, "LFE2"));
    let plan = BassPlan::new(&settings(0.0, &[]), &bed(&room), None, RATE);
    let mut input = silence(room.len(), 2048);
    input[a] = sine(50.0, 0.1, 2048);
    let out = run(&plan, &input, RATE);
    assert_eq!(out[a], input[a]);
    assert_eq!(peak(&out[b]), 0.0);
}

/// Loud bass is held below full scale without pulling the music down.
#[test]
fn test_a_loud_lfe_is_limited_alone() {
    let room = preset("5.1");
    let (c, lfe) = (index(&room, "C"), index(&room, "LFE"));
    let mut input = silence(room.len(), 9600);
    input[lfe] = sine(30.0, 0.7, 9600);
    input[c] = sine(500.0, 0.5, 9600);
    let out = run(
        &BassPlan::new(&BassSettings::default(), &bed(&room), None, RATE),
        &input,
        RATE,
    );
    let sub = peak(&out[lfe]);
    assert!((0.95..0.99).contains(&sub), "{sub}");
    assert_eq!(out[c], input[c]);
}

// ===== Rooms without a subwoofer =====

#[test]
fn test_without_a_subwoofer_the_large_fronts_take_the_bass() {
    let room = five();
    let lfe = room.len();
    let (fl, fr) = (index(&room, "FL"), index(&room, "FR"));
    let s = settings(10.0, &[("SL", 80.0)]);
    let plan = BassPlan::new(&s, &bed(&room), Some(lfe), RATE);
    let mut input = silence(room.len() + 1, RATE as usize);
    input[lfe] = sine(40.0, 0.05, RATE as usize);
    let out = run(&plan, &input, RATE);
    assert!((db((peak(&out[fl]) + peak(&out[fr])) / 0.05) - 10.0).abs() < 0.01);
    assert_eq!(out[fl], out[fr]);
    assert_eq!(peak(&out[lfe]), 0.0, "nothing is left on the LFE channel");
    assert_eq!(peak(&out[index(&room, "C")]), 0.0);

    // A small surround's bass goes the same way, at its own level.
    let mut input = silence(room.len() + 1, RATE as usize);
    input[index(&room, "SL")] = sine(20.0, 0.1, RATE as usize);
    let out = run(&plan, &input, RATE);
    let end = RATE as usize / 2..;
    let got = peak(&out[fl][end.clone()]) + peak(&out[fr][end]);
    assert!((got - 0.1).abs() < 0.001, "{got}");
}

#[test]
fn test_small_speakers_alone_keep_their_bass_and_are_spared_the_lfe() {
    let room = preset("stereo");
    let s = settings(10.0, &[("FL", 80.0), ("FR", 80.0)]);
    let plan = BassPlan::new(&s, &bed(&room), Some(2), RATE);
    let input = vec![
        sine(40.0, 0.2, 4096),
        sine(60.0, 0.2, 4096),
        sine(50.0, 0.2, 4096),
    ];
    let out = run(&plan, &input, RATE);
    assert_eq!(out[..2], input[..2]);
    assert_eq!(peak(&out[2]), 0.0);

    // Large speakers behind the listener are no place for it either.
    let room = five();
    let s = settings(10.0, &[("FL", 80.0), ("FR", 80.0), ("C", 80.0)]);
    let plan = BassPlan::new(&s, &bed(&room), Some(room.len()), RATE);
    assert_eq!(plan.bass_channels().count(), 0);
}

/// A subwoofer that is in the layout but not wired is no place for bass.
#[test]
fn test_an_unwired_subwoofer_gets_nothing() {
    let room = preset("5.1");
    let lfe = index(&room, "LFE");
    let mut speakers = bed(&room);
    speakers[lfe].plays = false;
    let plan = BassPlan::new(&settings(0.0, &[("SL", 80.0)]), &speakers, None, RATE);
    let mut input = silence(room.len(), RATE as usize);
    input[lfe] = sine(40.0, 0.1, RATE as usize);
    let out = run(&plan, &input, RATE);
    assert_eq!(peak(&out[lfe]), 0.0);
    let fronts = peak(&out[0]) + peak(&out[1]);
    assert!((fronts - 0.1).abs() < 1e-3, "{fronts}");
}

/// Bass onto fronts that are already loud stays under full scale.
#[test]
fn test_bass_on_the_fronts_cannot_clip() {
    let room = preset("stereo");
    let plan = BassPlan::new(&BassSettings::default(), &bed(&room), Some(2), RATE);
    let input = vec![sine(40.0, 0.7, 9600); 3];
    let out = run(&plan, &input, RATE);
    assert!(peak(&out[0]) < 0.99 && peak(&out[0]) > 0.9);
    assert_eq!(out[0], out[1], "the image does not move");
}

// ===== Changes while playing =====

fn largest_step(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn test_changes_glide() {
    let room = preset("2.1");
    let (fl, sub) = (index(&room, "FL"), index(&room, "LFE"));
    let plan = |s: BassSettings| Some(BassPlan::new(&s, &bed(&room), None, RATE));
    let plans = [
        plan(settings(0.0, &[])),
        plan(settings(0.0, &[("FL", 80.0)])),
        plan(settings(0.0, &[("FL", 200.0)])),
        None,
        plan(settings(6.0, &[("FL", 80.0)])),
    ];
    let tone = sine(60.0, 0.3, plans.len() * 8 * BLOCK);
    let mut stage = BassStage::default();
    let (mut main, mut low) = (Vec::new(), Vec::new());
    let mut out = AudioBlock::silence(0, 0, RATE);
    for (i, chunk) in tone.chunks(BLOCK).enumerate() {
        // Set again every block, as the engine does: only changes count.
        stage.set(plans[i / 8].clone(), i > 0);
        let mut b = AudioBlock::silence(room.len(), BLOCK, RATE);
        b.channels[fl].copy_from_slice(chunk);
        stage.process(&b, &mut out);
        main.extend_from_slice(&out.channels[fl]);
        low.extend_from_slice(&out.channels[sub]);
    }
    let tone_step = largest_step(&tone);
    assert!(largest_step(&main) < 1.6 * tone_step, "main speaker");
    assert!(largest_step(&low) < 1.6 * tone_step, "subwoofer");
    // The second plan is in force: 60 Hz is shared by both.
    let part = 12 * BLOCK..15 * BLOCK;
    assert!(peak(&main[part.clone()]) < 0.15 && peak(&low[part]) > 0.15);
}

/// The same plan on other channels (somebody starts listening in, so the bed
/// becomes the whole layout) is not heard, even without a glide.
#[test]
fn test_speakers_may_change_channels() {
    let room = preset("2.1");
    let s = settings(0.0, &[("FL", 80.0)]);
    let plan = |order: [usize; 3]| {
        let mut speakers = bed(&room);
        for (s, channel) in speakers.iter_mut().zip(order) {
            s.channel = channel;
        }
        Some(BassPlan::new(&s, &speakers, None, RATE))
    };
    let tone = sine(60.0, 0.3, 8 * BLOCK);
    let play = |change: bool| {
        let mut stage = BassStage::default();
        let mut out = AudioBlock::silence(0, 0, RATE);
        let mut heard = [Vec::new(), Vec::new()];
        for (i, chunk) in tone.chunks(BLOCK).enumerate() {
            let order = if change && i >= 4 {
                [2, 0, 1]
            } else {
                [0, 1, 2]
            };
            stage.set(plan(order), false);
            let mut b = AudioBlock::silence(3, BLOCK, RATE);
            b.channels[order[index(&room, "FL")]].copy_from_slice(chunk);
            stage.process(&b, &mut out);
            for (h, id) in heard.iter_mut().zip(["FL", "LFE"]) {
                h.extend_from_slice(&out.channels[order[index(&room, id)]]);
            }
        }
        heard
    };
    assert_eq!(play(true), play(false));
}

#[test]
fn test_reset_forgets_the_old_audio() {
    let room = preset("2.1");
    let s = settings(0.0, &[("FL", 80.0)]);
    let mut stage = BassStage::default();
    stage.set(Some(BassPlan::new(&s, &bed(&room), None, RATE)), false);
    let mut b = AudioBlock::silence(room.len(), BLOCK, RATE);
    b.channels[0] = sine(50.0, 0.5, BLOCK);
    let mut out = AudioBlock::silence(0, 0, RATE);
    stage.process(&b, &mut out);
    stage.reset();
    let quiet = AudioBlock::silence(room.len(), BLOCK, RATE);
    stage.process(&quiet, &mut out);
    assert!(out.channels.iter().flatten().all(|x| *x == 0.0));
}

// ===== Settings =====

#[test]
fn test_settings_are_checked() {
    assert!(BassSettings::default().validate().is_ok());
    assert!(settings(-20.0, &[("FL", 40.0)]).validate().is_ok());
    assert!(settings(15.0, &[("FL", 250.0)]).validate().is_ok());
    for bad in [
        settings(15.1, &[]),
        settings(f32::NAN, &[]),
        settings(0.0, &[("FL", 39.0)]),
        settings(0.0, &[("FL", 251.0)]),
        settings(0.0, &[("FL", f32::NAN)]),
        settings(0.0, &[("FL", 80.0), ("FL", 90.0)]),
    ] {
        assert!(bad.validate().is_err(), "{bad:?}");
    }
}

#[test]
fn test_settings_keep_only_what_differs() {
    let mut s = BassSettings::default();
    assert_eq!(s.speaker("FL").size, SpeakerSize::Large);
    assert_eq!(s.speaker("FL").crossover_hz, 80.0);
    s.set_speaker(SpeakerBass {
        size: SpeakerSize::Small,
        ..s.speaker("FL")
    });
    assert_eq!(s.speakers.len(), 1);
    assert_eq!(s.speaker("FL").size, SpeakerSize::Small);
    s.set_speaker(SpeakerBass {
        size: SpeakerSize::Large,
        ..s.speaker("FL")
    });
    assert_eq!(s, BassSettings::default());
    let read: BassSettings =
        serde_json::from_str(r#"{"speakers": [{"speaker_id": "C", "size": "small"}]}"#).unwrap();
    assert_eq!(read, settings(10.0, &[("C", 80.0)]));
}
