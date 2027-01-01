// SPDX-License-Identifier: Apache-2.0

//! Headphone sound: the formula for a ball, and measured ears.

mod spherical_head {
    use audio_ninja::hrtf::{virtual_speakers, SphericalHeadVirtualizer};

    fn tone(hz: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| 0.5 * (2.0 * std::f32::consts::PI * hz * i as f32 / 48_000.0).sin())
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        let x = &x[2000..];
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Lag (samples) at which `b` best matches `a` delayed.
    fn lag(a: &[f32], b: &[f32]) -> i32 {
        (-40i32..=40)
            .max_by(|&p, &q| {
                let c = |l: i32| -> f32 {
                    (100..a.len() - 100)
                        .map(|i| a[i] * b[(i as i32 + l) as usize])
                        .sum()
                };
                c(p).total_cmp(&c(q))
            })
            .unwrap()
    }

    #[test]
    fn test_layouts() {
        assert_eq!(virtual_speakers(2), vec![Some(30.0), Some(-30.0)]);
        assert_eq!(
            virtual_speakers(6)[3],
            None,
            "5.1: the LFE is the fourth channel"
        );
        assert_eq!(virtual_speakers(8).len(), 8);
    }

    #[test]
    fn test_six_point_one_comes_from_its_own_places() {
        // WAVE order: front left and right, centre, LFE, back, sides.
        let hear = |channel: usize| {
            let mut input = vec![vec![0.0; 9600]; 7];
            input[channel] = tone(6_000.0, 9600);
            let (l, r) = SphericalHeadVirtualizer::new(48_000).process(&input);
            20.0 * (rms(&l) / rms(&r)).log10()
        };
        for (channel, side) in [(0, 1.0), (1, -1.0), (5, 1.0), (6, -1.0)] {
            assert!(
                hear(channel) * side > 6.0,
                "channel {channel}: {}",
                hear(channel)
            );
        }
        for channel in [2, 4] {
            assert!(hear(channel).abs() < 0.1, "channel {channel}");
        }
        assert_eq!(virtual_speakers(7)[3], None, "the LFE has no place");
    }

    #[test]
    fn test_front_left_speaker_reaches_the_left_ear_first_and_louder() {
        // Stereo with only the left channel: the speaker at 30° left.
        let n = 9600;
        let mut v = SphericalHeadVirtualizer::new(48_000);
        // Broadband clicks show the delay; a high tone shows the shadow.
        let mut clicks = vec![0.0f32; n];
        for i in (500..n).step_by(1200) {
            clicks[i] = 1.0;
        }
        let (l, r) = v.process(&[clicks, vec![0.0; n]]);
        let itd = lag(&l, &r);
        // Woodworth for 30°: (a/c)(sin θ + θ) ≈ 267 µs ≈ 12.8 samples.
        assert!((12..=14).contains(&itd), "interaural delay {itd} samples");

        let mut v = SphericalHeadVirtualizer::new(48_000);
        let (l, r) = v.process(&[tone(8_000.0, n), vec![0.0; n]]);
        let ild = 20.0 * (rms(&l) / rms(&r)).log10();
        assert!(ild > 10.0, "high frequencies are shadowed: {ild:.1} dB");

        let mut v = SphericalHeadVirtualizer::new(48_000);
        let (l, r) = v.process(&[tone(100.0, n), vec![0.0; n]]);
        let ild = 20.0 * (rms(&l) / rms(&r)).log10();
        assert!(
            ild.abs() < 1.0,
            "low frequencies pass the head: {ild:.2} dB"
        );
    }

    #[test]
    fn test_blocks_join_seamlessly() {
        let input = vec![tone(1_000.0, 4096), tone(3_000.0, 4096)];
        let mut whole = SphericalHeadVirtualizer::new(48_000);
        let (wl, wr) = whole.process(&input);
        let mut split = SphericalHeadVirtualizer::new(48_000);
        let (mut l, mut r) = (Vec::new(), Vec::new());
        for range in [0..1000, 1000..1001, 1001..3000, 3000..4096] {
            let part: Vec<Vec<f32>> = input.iter().map(|c| c[range.clone()].to_vec()).collect();
            let (a, b) = split.process(&part);
            l.extend(a);
            r.extend(b);
        }
        assert_eq!(l, wl);
        assert_eq!(r, wr);
    }

    #[test]
    fn test_lfe_is_centred_and_full_scale_stays_bounded() {
        let n = 4800;
        let mut channels = vec![vec![0.0f32; n]; 6];
        channels[3] = tone(60.0, n);
        let mut v = SphericalHeadVirtualizer::new(48_000);
        let (l, r) = v.process(&channels);
        assert_eq!(l, r, "the LFE reaches both ears alike");

        // Every main channel at full scale, in phase: a bounded sum.
        let full: Vec<f32> = tone(200.0, n).iter().map(|v| v * 2.0).collect();
        let mut v = SphericalHeadVirtualizer::new(48_000);
        let (l, _) = v.process(&vec![full; 6]);
        let peak = l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 2.0, "peak {peak}");
    }
}

mod measured {
    use std::f32::consts::TAU;
    use std::sync::Arc;

    use audio_ninja::hrtf::{Ears, Head, MeasuredVirtualizer, Response, Virtualizer};
    use audio_ninja::SpeakerLayout;
    use rustfft::num_complex::Complex32;
    use rustfft::FftPlanner;

    const RATE: u32 = 48_000;

    /// Level in dB at each of `hz` of an impulse response.
    fn levels(impulse: &[f32], rate: u32, hz: &[f32]) -> Vec<f32> {
        hz.iter()
            .map(|hz| {
                let sum: Complex32 = impulse
                    .iter()
                    .enumerate()
                    .map(|(i, x)| Complex32::from_polar(*x, -TAU * hz * i as f32 / rate as f32))
                    .sum();
                20.0 * sum.norm().max(1e-9).log10()
            })
            .collect()
    }

    /// The impulse responses that a virtualizer has for one channel.
    fn impulses(head: &Head, channels: usize, channel: usize) -> [Vec<f32>; 2] {
        let mut input = vec![vec![0.0; 2048]; channels];
        input[channel][0] = 1.0;
        let (l, r) = Virtualizer::new(head, RATE).process(&input);
        [l, r]
    }

    /// From 1 to 16 kHz, a third of an octave apart.
    fn bands() -> Vec<f32> {
        (0..=12)
            .map(|i| 1000.0 * 2f32.powf(i as f32 / 3.0))
            .collect()
    }

    fn difference(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.len() as f32
    }

    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut x = seed;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 - 0.5
        };
        (0..n).map(|_| next()).collect()
    }

    #[test]
    fn test_the_included_ears_are_as_measured() {
        let ears = Ears::standard();
        let about = ears.about();
        assert_eq!(about.directions, 710);
        assert_eq!((about.lowest, about.highest), (-40.0, 90.0));
        assert!(about.name.contains("KEMAR") && about.license.contains("MIT"));
        // From the measurement itself, with another program: 30° to the left
        // reaches the right ear 249 µs later, and 7 dB (1 kHz) to 11 dB
        // (4 kHz) quieter. Straight ahead both ears hear the same.
        let side = ears.towards(30.0, 0.0);
        assert!((side.itd_us - 249.0).abs() < 20.0, "{}", side.itd_us);
        let gap = |r: &Response, hz: f32| {
            let k = (hz / 187.5) as usize;
            r.level_db[0][k] - r.level_db[1][k]
        };
        assert!((gap(&side, 1_000.0) - 6.9).abs() < 1.0);
        assert!((gap(&side, 4_000.0) - 11.5).abs() < 2.0);
        let front = ears.towards(0.0, 0.0);
        assert!(front.itd_us.abs() < 5.0 && gap(&front, 4_000.0).abs() < 0.1);
        // The head is symmetrical.
        let other = ears.towards(-30.0, 0.0);
        assert!((other.itd_us + side.itd_us).abs() < 5.0);
        assert!(difference(&other.level_db[1], &side.level_db[0]) < 0.1);
    }

    #[test]
    fn test_going_around_the_head_has_no_jumps() {
        let ears = Ears::standard();
        for elevation in [0.0f32, 17.0, 45.0, -25.0] {
            let mut last = ears.towards(-1.0, elevation);
            for azimuth in 0..360 {
                let now = ears.towards(azimuth as f32, elevation);
                let what = format!("{azimuth}°, {elevation}° up");
                assert!((now.itd_us - last.itd_us).abs() < 30.0, "{what}: delay");
                for ear in 0..2 {
                    let step = difference(&now.level_db[ear], &last.level_db[ear]);
                    assert!(step < 2.0, "{what}: {step} dB on average");
                }
                last = now;
            }
        }
    }

    #[test]
    fn test_filters_have_the_level_and_the_delay() {
        let hz: Vec<f32> = (2..80).map(|k| k as f32 * 187.5).collect();
        for (azimuth, elevation) in [(0.0, 0.0), (30.0, 0.0), (-110.0, 0.0), (45.0, 45.0)] {
            let response = Ears::standard().towards(azimuth, elevation);
            for rate in [44_100, 48_000, 96_000, 192_000] {
                let [left, right] = response.impulses(rate, &mut FftPlanner::new());
                for (impulse, wanted) in [&left, &right].into_iter().zip(&response.level_db) {
                    let got = levels(impulse, rate, &hz);
                    // In the deepest notches a short filter is less exact.
                    let off = difference(&got, &wanted[2..80]);
                    assert!(off < 0.5, "{azimuth}° at {rate} Hz: {off} dB");
                }
            }
        }
        // Flat ears leave the delay alone: exactly so much later.
        let flat = Response {
            itd_us: 300.0,
            level_db: [vec![0.0; 129], vec![0.0; 129]],
        };
        let [left, right] = flat.impulses(RATE, &mut FftPlanner::new());
        let centre = |h: &[f32]| {
            let w = TAU * 1_000.0 / RATE as f32;
            let sum: Complex32 = h
                .iter()
                .enumerate()
                .map(|(i, x)| Complex32::from_polar(*x, w * (i as f32 - 36.0)))
                .sum();
            sum.arg() / w
        };
        let later = (centre(&right) - centre(&left)) / RATE as f32 * 1e6;
        assert!((later - 300.0).abs() < 1.0, "{later}");
    }

    /// What the formula can't do: front and back differ, and so does above.
    #[test]
    fn test_measured_ears_tell_front_from_back_and_up() {
        let (ball, ears) = (Head::Sphere, Head::standard());
        // 6.1 has one channel in front and one behind.
        let front_back = |head| {
            let [front, _] = impulses(head, 7, 2);
            let [back, _] = impulses(head, 7, 4);
            let of = |h: &[f32]| levels(h, RATE, &bands());
            difference(&of(&front), &of(&back))
        };
        assert!(front_back(&ball) < 0.01, "{}", front_back(&ball));
        assert!(front_back(&ears) > 3.0, "{}", front_back(&ears));

        // A speaker at 30° left, and one 45° above it.
        let mut room = SpeakerLayout::from_preset("stereo").unwrap().speakers;
        let mut above = |head| {
            let mut of = |elevation| {
                room[0].elevation = elevation;
                let mut input = vec![vec![0.0; 2048]; 2];
                input[0][0] = 1.0;
                let (l, _) = Virtualizer::for_speakers(head, RATE, &room).process(&input);
                levels(&l, RATE, &bands())
            };
            difference(&of(0.0), &of(45.0))
        };
        let (with_ball, with_ears) = (above(&ball), above(&ears));
        assert!(
            with_ears > 3.0 && with_ears > 2.0 * with_ball,
            "{with_ears} {with_ball}"
        );
    }

    #[test]
    fn test_as_loud_as_the_formula() {
        // So that changing the ears doesn't change the volume: 1.5 dB at
        // most, for noise from any channel with as much bass as music has.
        for channel in 0..8 {
            let loud = |head| {
                let mut input = vec![vec![0.0; 24_000]; 8];
                let mut low = 0.0;
                input[channel] = noise(24_000, 7)
                    .into_iter()
                    .map(|x| {
                        low += 0.1 * (x - low);
                        low
                    })
                    .collect();
                let (l, r) = Virtualizer::new(head, RATE).process(&input);
                let sum: f32 = l.iter().chain(&r).map(|x| x * x).sum();
                10.0 * sum.log10()
            };
            let gap = loud(&Head::standard()) - loud(&Head::Sphere);
            assert!(gap.abs() < 1.5, "channel {channel}: {gap} dB");
        }
    }

    #[test]
    fn test_blocks_of_any_size_join_seamlessly() {
        let input: Vec<Vec<f32>> = (0..5).map(|c| noise(9_000, 10 + c)).collect();
        let (wl, wr) = MeasuredVirtualizer::new(Ears::standard(), RATE).process(&input);
        let mut split = MeasuredVirtualizer::new(Ears::standard(), RATE);
        let (mut l, mut r) = (Vec::new(), Vec::new());
        for range in [0..1, 1..1, 1..1025, 1025..1100, 1100..6000, 6000..9000] {
            let part: Vec<Vec<f32>> = input.iter().map(|c| c[range.clone()].to_vec()).collect();
            let (a, b) = split.process(&part);
            assert_eq!((a.len(), b.len()), (range.len(), range.len()));
            l.extend(a);
            r.extend(b);
        }
        for (whole, split) in [(wl, l), (wr, r)] {
            let off = whole.iter().zip(&split).map(|(a, b)| (a - b).abs());
            assert!(off.fold(0.0, f32::max) < 1e-5);
        }
    }

    #[test]
    fn test_turning_the_room_doesnt_click() {
        let n = 1024;
        let tone = |from: usize| -> Vec<Vec<f32>> {
            let at = |i: usize| 0.5 * (TAU * 300.0 * (from + i) as f32 / RATE as f32).sin();
            vec![(0..n).map(at).collect()]
        };
        let mut v = MeasuredVirtualizer::new(Ears::standard(), RATE);
        let (mut l, mut r) = (Vec::new(), Vec::new());
        for block in 0..8 {
            if block == 4 {
                v.set_rotation(90.0);
            }
            let (a, b) = v.process(&tone(block * n));
            l.extend(a);
            r.extend(b);
        }
        // A step would bend the tone far more than it bends itself.
        let bend = |x: &[f32]| {
            let bends = x.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs());
            bends.fold(0.0, f32::max)
        };
        for ear in [&l, &r] {
            assert!(bend(&ear[3 * n..6 * n]) < 1.5 * bend(&ear[n..3 * n]).max(bend(&ear[6 * n..])));
        }
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        assert!(
            energy(&l[6 * n..]) > 1.2 * energy(&r[6 * n..]),
            "it turned to the left"
        );
    }

    #[test]
    fn test_lfe_is_centred_and_in_time_with_the_rest() {
        let [l, r] = impulses(&Head::standard(), 6, 3);
        let off = l.iter().zip(&r).map(|(l, r)| (l - r).abs());
        assert!(
            off.fold(0.0, f32::max) < 1e-5,
            "the LFE reaches both ears alike"
        );
        let peak = |x: &[f32]| (0..x.len()).max_by(|a, b| x[*a].total_cmp(&x[*b])).unwrap();
        let [centre, _] = impulses(&Head::standard(), 6, 2);
        assert!(peak(&l).abs_diff(peak(&centre)) <= 12);
        // Every channel at full scale, in phase: a bounded sum.
        let full = (0..4800).map(|i| (TAU * 200.0 * i as f32 / RATE as f32).sin());
        let input = vec![full.collect::<Vec<f32>>(); 6];
        let (l, _) = Virtualizer::new(&Head::standard(), RATE).process(&input);
        assert!(l.iter().all(|x| x.abs() < 2.0));
    }

    #[test]
    fn test_heads_are_the_same_if_read_once() {
        assert_eq!(Head::standard(), Head::standard());
        assert_ne!(Head::standard(), Head::Sphere);
        let again = Ears::from_bytes(&Ears::standard().to_bytes()).unwrap();
        assert_ne!(Head::Measured(Arc::new(again)), Head::standard());
    }

    #[test]
    fn test_the_file_of_ears_is_read_whole_or_not_at_all() {
        let file = Ears::standard().to_bytes();
        assert_eq!(Ears::from_bytes(&file).unwrap().to_bytes(), file);
        assert!(Ears::from_bytes(&file[..file.len() - 1]).is_none());
        assert!(Ears::from_bytes(&file[..20]).is_none());
        assert!(Ears::from_bytes(b"").is_none());
        // A level far out of range, and a length that isn't there.
        let mut bad = file.clone();
        let end = bad.len();
        bad[end - 2..].copy_from_slice(&i16::MAX.to_le_bytes());
        assert!(Ears::from_bytes(&bad).is_none());
        let mut bad = file;
        bad[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Ears::from_bytes(&bad).is_none());
    }
}

mod sofa {
    use audio_ninja::hrtf::{Ears, SofaError};

    fn file(name: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/tests/fixtures/sofa/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    /// The same ears, written in the ways that programs write SOFA files: by
    /// the netCDF-4 library, as an older and as the newest kind of HDF5. The
    /// second and third have the head somewhere else, looking elsewhere, the
    /// ears in the other order, and a part of the delay as a number.
    #[test]
    fn test_all_ways_to_write_a_file_give_the_same_ears() {
        let real = Ears::standard();
        for name in ["netcdf.sofa", "old-group.sofa", "newest.sofa"] {
            let ears = Ears::from_sofa(&file(name)).unwrap();
            let about = ears.about();
            assert_eq!(about.directions, 28, "{name}");
            assert_eq!((about.lowest, about.highest), (-30.0, 90.0), "{name}");
            assert_eq!(about.name, "MIT, KEMAR", "{name}");
            assert!(about.license.starts_with("Free"), "{name}");
            for azimuth in (0..360).step_by(30) {
                let (got, wanted) = (
                    ears.towards(azimuth as f32, 0.0),
                    real.towards(azimuth as f32, 0.0),
                );
                let what = format!("{name}, {azimuth}°");
                assert!((got.itd_us - wanted.itd_us).abs() < 12.0, "{what}");
                // The average of 28 directions is another one than that of 710.
                for (got, wanted) in got.level_db.iter().zip(&wanted.level_db) {
                    let off = got.iter().zip(wanted).map(|(a, b)| (a - b).abs());
                    let off = off.sum::<f32>() / got.len() as f32;
                    assert!(off < 2.0, "{what}: {off} dB");
                }
            }
        }
    }

    #[test]
    fn test_what_isnt_ears_is_refused_in_words() {
        let why = |file: &[u8]| Ears::from_sofa(file).unwrap_err().to_string();
        assert!(why(b"").contains("isn't an HDF5 file"));
        assert!(why(b"RIFF....WAVEfmt ").contains("isn't an HDF5 file"));
        let whole = file("old-group.sofa");
        assert!(why(&whole[..whole.len() / 3]).contains("damaged or cut off"));
        // The same file, saying that it has something else in it.
        let change = |from: &[u8], to: &[u8]| {
            let mut file = whole.clone();
            let places = (0..file.len() - from.len()).filter(|i| file[*i..].starts_with(from));
            for at in places.collect::<Vec<_>>() {
                file[at..at + to.len()].copy_from_slice(to);
            }
            file
        };
        let other = Ears::from_sofa(&change(b"SOFA", b"NOPE"));
        assert!(matches!(other, Err(SofaError::NotSofa(_))));
        assert!(why(&change(b"FIR", b"SOS")).contains("only impulse responses"));
        assert!(why(&change(b"Data.IR", b"Data.XX")).contains("no impulse responses"));
    }
}
