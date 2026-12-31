// SPDX-License-Identifier: Apache-2.0

//! How noisy the room is while music plays in it, tried in calculated rooms:
//! speakers with echoes, a microphone, and noise that comes and goes. Nothing
//! here was measured in a real room.

use audio_ninja::calibration::convolve;
use audio_ninja::decode::FileDecoder;
use audio_ninja::room_noise::*;
use audio_ninja::AudioBlock;

/// Numbers between −1 and 1, the same every time.
struct Shaky(u32);

impl Shaky {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// Noise with most of its power low, as fans make it.
    fn fan(&mut self, samples: usize) -> Vec<f32> {
        let mut low = 0.0;
        (0..samples)
            .map(|_| {
                low += 0.3 * (self.next() - low);
                2.0 * low
            })
            .collect()
    }
}

/// From a speaker to the microphone: the straight way, and echoes that die
/// away in 0.4 s.
fn way(seed: u32, millis: f32) -> Vec<f32> {
    let mut shaky = Shaky(seed);
    let straight = (millis * 16.0) as usize;
    let echoes = (0.4 * RATE as f32) as usize;
    let mut response = vec![0.0; straight + echoes];
    response[straight] = 1.0;
    for i in 40..echoes {
        response[straight + i] = 0.05 * shaky.next() * (-6.9 * i as f32 / echoes as f32).exp();
    }
    response
}

const fn at(seconds: f32) -> usize {
    (seconds * RATE as f32) as usize
}

/// Chords, a bass and a hi-hat, with quiet verses.
fn song(seconds: f32) -> Vec<Vec<f32>> {
    let mut shaky = Shaky(77);
    let mut out = vec![vec![0.0; at(seconds)]; 2];
    let tone = |t: f32, hz: f32| (std::f32::consts::TAU * ((t * hz) % 1.0)).sin();
    for i in 0..at(seconds) {
        let t = i as f32 / RATE as f32;
        let bar = (t / 2.0) as usize;
        let root = [220.0, 174.6, 261.6, 196.0][bar % 4];
        let struck = (-3.0 * ((t * 2.0) % 1.0)).exp();
        let loud = if (bar / 3) % 3 == 2 { 0.15 } else { 1.0 };
        for (c, out) in out.iter_mut().enumerate() {
            let mut x = 0.6 * tone(t, root / 4.0);
            for (k, interval) in [1.0, 1.26, 1.5].into_iter().enumerate() {
                for h in 1..6 {
                    let hz = root * interval * h as f32 * (1.0 + 0.001 * c as f32);
                    x += struck * tone(t, hz) / (h * (k + 2)) as f32;
                }
            }
            if (t * 8.0) % 1.0 < 0.15 {
                x += 0.3 * shaky.next();
            }
            out[i] = 0.12 * loud * x;
        }
    }
    out
}

/// A recording, over and over.
fn recording(name: &str, seconds: f32) -> Vec<f32> {
    let path = format!("{}/tests/fixtures/noise/{name}", env!("CARGO_MANIFEST_DIR"));
    let mut file = FileDecoder::open(path.as_ref()).unwrap();
    let mut reel = Reel::default();
    let mut frames = 0;
    let rate = file.info().sample_rate;
    let time = |frames: usize| (frames as f64 / f64::from(rate) * 1e9) as i64;
    while let Some(block) = file.read_block(4096).unwrap() {
        let channel = std::iter::once(&block.channels[0][..]);
        reel.push(time(frames), rate, channel);
        frames += block.frame_len();
    }
    let once = reel.read(0, 0, frames * RATE as usize / rate as usize);
    once.into_iter().cycle().take(at(seconds)).collect()
}

struct Scene {
    music: Vec<Vec<f32>>,
    /// What else there is at the microphone.
    noise: Vec<f32>,
    /// The volume at a time.
    volume: fn(f32) -> f32,
    lift: Lift,
    /// When the microphone is moved.
    moved: f32,
}

/// How much louder the music was, second by second.
struct Heard(Vec<f32>);

impl Heard {
    fn span(&self, from: usize, to: usize) -> impl Iterator<Item = f32> + '_ {
        self.0[from..to].iter().copied()
    }

    fn most(&self, from: usize, to: usize) -> f32 {
        self.span(from, to).fold(0.0, f32::max)
    }

    fn least(&self, from: usize, to: usize) -> f32 {
        self.span(from, to).fold(f32::INFINITY, f32::min)
    }
}

impl Scene {
    fn new(music: Vec<Vec<f32>>) -> Self {
        // The microphone itself hisses.
        let mut shaky = Shaky(5);
        let noise = music[0].iter().map(|_| 0.0003 * shaky.next()).collect();
        Self {
            music,
            noise,
            volume: |_| 0.1,
            lift: Lift::Everything,
            moved: f32::INFINITY,
        }
    }

    fn with(mut self, noise: &[f32], gain: f32, from: f32, to: f32) -> Self {
        let there = at(from)..at(to).min(self.noise.len());
        for i in there {
            self.noise[i] += gain * noise[i];
        }
        self
    }

    fn play(&self) -> Heard {
        let ways = [way(1, 55.0), way(2, 58.0)];
        let mut echoes: Vec<Vec<f32>> = vec![Vec::new(); 2];
        for (heard, (music, way)) in echoes.iter_mut().zip(self.music.iter().zip(&ways)) {
            *heard = convolve(music, way);
        }
        if self.moved.is_finite() {
            for (c, heard) in echoes.iter_mut().enumerate() {
                let there = convolve(&self.music[c], &way(7 + c as u32, 57.0 - 1.5 * c as f32));
                let from = at(self.moved);
                heard.truncate(from);
                heard.extend(&there[from..]);
            }
        }
        let mut listener = RoomListener::new(2);
        let mut boost = Boost::default();
        let mut by_second = Vec::new();
        for (k, noise) in self.noise.as_chunks::<BLOCK>().0.iter().enumerate() {
            let t = k as f32 * BLOCK_SECONDS;
            let volume = (self.volume)(t);
            // The boost is taken for the same at once everywhere in the room.
            let gain = volume * 10f32.powf(boost.db() / 20.0);
            let range = k * BLOCK..(k + 1) * BLOCK;
            let loud =
                |x: &Vec<f32>| -> Vec<f32> { x[range.clone()].iter().map(|x| gain * x).collect() };
            let mut heard: Vec<f32> = noise.to_vec();
            for echo in &echoes {
                for (h, e) in heard.iter_mut().zip(loud(echo)) {
                    *h += e;
                }
            }
            let played: Vec<Vec<f32>> = self.music.iter().map(loud).collect();
            listener.listen(&heard, &played, volume, (self.lift, boost.db()));
            if let Some(needed) = listener.needed_db() {
                boost.follow(needed, BLOCK_SECONDS, 6.0);
            }
            if by_second.len() < t as usize + 1 {
                by_second.push(boost.db());
            }
        }
        Heard(by_second)
    }
}

#[test]
fn a_fan_makes_the_music_louder_and_the_music_itself_does_not() {
    let fan = Shaky(9).fan(at(60.0));
    for music in [song(60.0), vec![recording("speech.flac", 60.0); 2]] {
        let heard = Scene::new(music).with(&fan, 0.012, 20.0, 32.0).play();
        assert!(heard.most(0, 20) < 0.7, "{:?}", heard.0);
        assert!(heard.least(31, 32) > 4.0, "{:?}", heard.0);
        // Quieter again only slowly.
        assert!(heard.least(36, 37) > 3.0, "{:?}", heard.0);
        assert!(heard.most(58, 60) < 2.0, "{:?}", heard.0);
    }
}

#[test]
fn loud_music_needs_no_help_against_a_fan() {
    let fan = Shaky(9).fan(at(30.0));
    let mut scene = Scene::new(song(30.0)).with(&fan, 0.004, 12.0, 30.0);
    scene.volume = |_| 1.0;
    let heard = scene.play();
    assert!(heard.most(0, 30) < 1.0, "{:?}", heard.0);
}

#[test]
fn a_steady_sound_does_not_move() {
    let fan = Shaky(9).fan(at(40.0));
    let mut shaky = Shaky(3);
    let music = (0..2).map(|_| shaky.fan(at(40.0)).iter().map(|x| 0.2 * x).collect());
    let scene = Scene::new(music.collect());
    let quiet = scene.play();
    assert_eq!(quiet.most(0, 40), 0.0, "{:?}", quiet.0);
    let noisy = Scene::new(scene.music).with(&fan, 0.012, 10.0, 40.0).play();
    let (least, most) = (noisy.least(25, 40), noisy.most(25, 40));
    assert!(least > 3.0 && most - least < 0.2, "{:?}", noisy.0);
}

#[test]
fn talking_and_knocks_do_not_count() {
    for name in ["speech.flac", "knocks.flac"] {
        let sound = recording(name, 30.0);
        let heard = Scene::new(song(30.0)).with(&sound, 0.1, 10.0, 30.0).play();
        assert!(heard.most(0, 30) < 1.0, "{name}: {:?}", heard.0);
    }
}

#[test]
fn turning_the_volume_is_no_noise() {
    let mut scene = Scene::new(song(45.0));
    scene.volume = |t| match t {
        15.0..30.0 => 0.4,
        _ => 0.1,
    };
    let heard = scene.play();
    assert!(heard.most(0, 45) < 1.0, "{:?}", heard.0);
}

#[test]
fn voices_alone_can_be_lifted() {
    let fan = Shaky(9).fan(at(30.0));
    let mut scene = Scene::new(song(30.0)).with(&fan, 0.012, 14.0, 30.0);
    // Nothing is filtered here: that the model is told of a filter that isn't
    // there must not make it run away.
    scene.lift = Lift::Voices;
    let heard = scene.play();
    assert!(
        heard.most(0, 14) < 1.0 && heard.least(28, 30) > 4.0,
        "{:?}",
        heard.0
    );
}

#[test]
fn a_moved_microphone_is_no_noise() {
    let mut scene = Scene::new(song(40.0));
    scene.moved = 14.0;
    let heard = scene.play();
    assert!(heard.most(0, 40) < 1.0, "{:?}", heard.0);
}

/// Samples of a reel that starts at 0, read by a clock that runs `fast`.
fn read(reel: &Reel, sample: usize, n: usize, fast: f64) -> Vec<f32> {
    let from = sample as f64 / f64::from(RATE) / (1.0 + fast);
    reel.read(0, (from * 1e9) as i64, n)
}

/// As the daemon does it: blocks with the time they are due, and a microphone
/// with a clock of its own, whose sound arrives late by turns.
#[test]
fn a_microphone_with_its_own_clock_is_followed() {
    const SECONDS: f32 = 50.0;
    let play = |fan: f32| {
        let music = song(SECONDS);
        let mut shaky = Shaky(21);
        let mut follower = RoomFollower::new(RATE);
        follower.set(Lift::Everything, 6.0);
        // What the engine has written so far, a quarter of a second ahead.
        let mut written = 0;
        let echo = convolve(&music[0], &way(1, 12.0));
        let mut in_the_room = Reel::default();
        let mut out = Vec::new();
        let mut boosted = vec![1.0f32; music[0].len() + 1];
        for k in 0..at(SECONDS - 1.0) / BLOCK {
            let now = k * BLOCK;
            while written < now + at(0.25) {
                let gain = 0.1 * 10f32.powf(follower.boost_db() / 20.0);
                let range = written..written + 1024;
                boosted[range.clone()].fill(gain);
                let channel = |c: usize| -> Vec<f32> {
                    music[c][range.clone()].iter().map(|x| gain * x).collect()
                };
                follower.played(&Played {
                    pts_ns: (written as f64 / f64::from(RATE) * 1e9) as i64,
                    rate: RATE,
                    volume: 0.1,
                    boost_db: follower.boost_db(),
                    outputs: vec![PlayedOn {
                        output: "speaker".into(),
                        behind_ns: 0,
                        channels: vec![channel(0)],
                    }],
                });
                let heard: Vec<f32> = range.clone().map(|i| boosted[i] * echo[i]).collect();
                in_the_room.push(
                    (written as f64 / f64::from(RATE) * 1e9) as i64,
                    RATE,
                    std::iter::once(&heard[..]),
                );
                written += 1024;
            }
            // 20 ms on its way, up to 6 ms more by turns.
            let mut heard = read(&in_the_room, now, BLOCK, 80e-6);
            let noisy = fan > 0.0 && now > at(28.0);
            for x in &mut heard {
                *x += 0.0003 * shaky.next() + if noisy { fan * shaky.next() } else { 0.0 };
            }
            let late = 0.020 + 0.003 * (1.0 + f64::from(shaky.next()));
            let end = (now + BLOCK) as f64 / f64::from(RATE) / (1.0 + 80e-6) + late;
            follower.heard(heard, (end * 1e9) as i64);
            if out.len() < now / RATE as usize + 1 {
                out.push(follower.boost_db());
            }
        }
        (Heard(out), follower.levels())
    };
    let (quiet, levels) = play(0.0);
    assert!(quiet.most(0, 49) < 1.0, "{:?}", quiet.0);
    assert!(levels.unwrap().music_above_db.unwrap() > 15.0, "{levels:?}");
    let (noisy, _) = play(0.006);
    assert!(noisy.most(0, 28) < 1.0, "{:?}", noisy.0);
    assert!(noisy.least(42, 49) > 3.0, "{:?}", noisy.0);
}

#[test]
fn a_reel_keeps_what_really_plays() {
    let mut reel = Reel::default();
    let ms = |t: f64| (t * 1e6) as i64;
    let block = |x: f32| vec![x; 480];
    // 10 ms each at 48 kHz.
    reel.push(ms(100.0), 48_000, std::iter::once(&block(0.5)[..]));
    reel.push(ms(110.0), 48_000, std::iter::once(&block(0.5)[..]));
    assert_eq!(reel.end_ns(), ms(120.0));
    let x = reel.read(0, ms(105.0), 100);
    assert!(x.iter().all(|x| (x - 0.5).abs() < 0.01), "{x:?}");
    // Before it there is nothing, after a jump something else.
    assert!(reel.read(0, ms(50.0), 100).iter().all(|x| *x == 0.0));
    reel.push(ms(105.0), 48_000, std::iter::once(&block(-0.5)[..]));
    assert_eq!(reel.end_ns(), ms(115.0));
    assert!((reel.read(0, ms(102.0), 1)[0] - 0.5).abs() < 0.02);
    assert!((reel.read(0, ms(110.0), 1)[0] + 0.5).abs() < 0.02);
    // A gap is silence.
    reel.push(ms(135.0), 48_000, std::iter::once(&block(0.5)[..]));
    assert_eq!(reel.read(0, ms(125.0), 1), [0.0]);
    assert!((reel.read(0, ms(140.0), 1)[0] - 0.5).abs() < 0.02);
}

#[test]
fn a_clock_is_followed_and_a_jump_is_noticed() {
    let mut shaky = Shaky(4);
    let mut clock = ArrivalClock::new(48_000);
    let block = 480;
    // 100 ppm slow: a block takes a little longer than 10 ms.
    let true_time = |i: usize| i as f64 * 0.010 * (1.0 + 100e-6);
    let mut off = Vec::new();
    for i in 1..12_000 {
        let late = 0.012 + 0.002 * (1.0 + f64::from(shaky.next()));
        assert!(clock.arrived(block, ((true_time(i) + late) * 1e9) as i64));
        off.push(clock.time_ns((i * block) as u64) as f64 / 1e9 - true_time(i) - 0.012);
    }
    // After half a minute it runs as fast as the true time.
    for (now, later) in off[3000..].iter().zip(&off[3100..]) {
        assert!((later - now).abs() < 50e-6, "{} in a second", later - now);
    }
    assert!(off.iter().all(|x| x.abs() < 0.0035));
    let gap = true_time(12_000) + 0.5;
    let on = (1..400).all(|i| clock.arrived(block, ((gap + true_time(i)) * 1e9) as i64));
    assert!(!on, "half a second is missing");
}

#[test]
fn lifting_never_goes_over_full_scale_nor_clicks() {
    let tone = |hz: f32| AudioBlock {
        sample_rate: 48_000,
        channels: vec![(0..1024)
            .map(|i| (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin())
            .collect()],
    };
    let mut lifter = Lifter::default();
    lifter.set(Lift::Everything, 6.0);
    let (gain, db) = lifter.process(&mut tone(1000.0), 0.1);
    assert!((gain - 1.995).abs() < 0.01 && db == 6.0);
    let (gain, db) = lifter.process(&mut tone(1000.0), 0.8);
    assert!((gain * 0.8 - 1.0).abs() < 1e-3 && (db - 1.94).abs() < 0.01);
    assert_eq!(lifter.process(&mut tone(1000.0), 1.0), (1.0, 0.0));

    // 46.875 Hz fits a block, so the tone goes on across them.
    let mut level = |hz: f32, db: f32| {
        lifter.set(Lift::Voices, db);
        let mut last = 0.0f32;
        let mut step = 0.0f32;
        for _ in 0..40 {
            let mut block = tone(hz);
            assert_eq!(lifter.process(&mut block, 0.1).0, 1.0);
            for x in &block.channels[0] {
                step = step.max((x - last).abs());
                last = *x;
            }
        }
        let mut block = tone(hz);
        lifter.process(&mut block, 0.1);
        let peak = block.channels[0].iter().fold(0.0f32, |a, x| a.max(x.abs()));
        (
            20.0 * peak.log10(),
            step / (std::f32::consts::TAU * hz / 48_000.0) / peak,
        )
    };
    let (voice, steepest) = level(46.875 * 42.0, 6.0);
    assert!((voice - 6.0).abs() < 0.2, "{voice}");
    assert!(steepest < 1.05, "a click: {steepest}");
    assert!(level(46.875 * 2.0, 6.0).0 < 0.3);
    assert!(level(46.875 * 42.0, 0.0).0.abs() < 0.1);
}
