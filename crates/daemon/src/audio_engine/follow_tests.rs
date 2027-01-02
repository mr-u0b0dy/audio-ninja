// SPDX-License-Identifier: Apache-2.0

//! One track after another without a pause: what two halves of a recording
//! become, against the recording in one piece.

use super::tests::{iamf_writer, layout_of, tapped, wait_for, write_signal};
use super::*;
use crate::processing::{LoudnessSetting, ProcessingConfig};
use audio_ninja::tone::ToneSettings;
use std::path::Path;

const SINK: &str = "null:8";
/// Where the recording is cut: not at the edge of any block.
const CUT: usize = 20_011;
const WHOLE: usize = 48_000;

/// A recording: no two frames and no two channels are alike.
fn music(frame: usize, channel: usize) -> f32 {
    let t = frame as f32 / 48_000.0;
    let hz = 220.0 * (channel + 1) as f32;
    0.3 * (std::f32::consts::TAU * hz * t).sin() + 0.2 * (std::f32::consts::TAU * 57.3 * t).cos()
}

fn write(path: &Path, rate: u32, channels: u16, frames: std::ops::Range<usize>) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for frame in frames {
        for channel in 0..usize::from(channels) {
            w.write_sample(music(frame, channel)).unwrap();
        }
    }
    w.finalize().unwrap();
}

struct Rig {
    dir: tempfile::TempDir,
    _engine: AudioEngine,
    h: AudioEngineHandle,
    tap: OutputTap,
}

fn rig() -> Rig {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_default_sink(SINK.into()).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    Rig {
        dir: tempfile::tempdir().unwrap(),
        _engine: engine,
        h,
        tap,
    }
}

impl Rig {
    fn file(
        &self,
        name: &str,
        rate: u32,
        channels: u16,
        frames: std::ops::Range<usize>,
    ) -> PathBuf {
        let path = self.dir.path().join(name);
        write(&path, rate, channels, frames);
        path
    }

    fn follow_with(&self, path: &Path) {
        let id = path.file_stem().unwrap().to_string_lossy().into_owned();
        let next = Next::open(id, path.to_path_buf()).unwrap();
        self.h.set_next(Some(next)).unwrap();
    }

    /// Play `first` and then the others, each after the one before it.
    fn play(&self, first: &Path, others: &[&Path]) -> Vec<Vec<f32>> {
        self.h.load(first.to_path_buf()).unwrap();
        let mut others = others.iter();
        others.by_ref().take(1).for_each(|p| self.follow_with(p));
        self.h.play().unwrap();
        for path in others {
            let loads = self.h.snapshot().load_seq;
            assert!(wait_for(Duration::from_secs(5), || {
                self.h.snapshot().load_seq > loads
            }));
            self.follow_with(path);
        }
        self.finish()
    }

    fn finish(&self) -> Vec<Vec<f32>> {
        let ended = || self.h.snapshot().state == PlayState::Stopped;
        assert!(wait_for(Duration::from_secs(10), ended), "never ended");
        assert_eq!(self.h.snapshot().underruns, 0);
        tapped(&self.tap, SINK)
    }
}

/// The same in one piece and cut in two, with everything set by `set_up`.
fn whole_and_halves(
    channels: u16,
    set_up: impl Fn(&AudioEngineHandle),
) -> (Vec<Vec<f32>>, Vec<Vec<f32>>) {
    let (one, two) = (rig(), rig());
    set_up(&one.h);
    set_up(&two.h);
    let whole = one.file("whole.wav", 48_000, channels, 0..WHOLE);
    let a = two.file("a.wav", 48_000, channels, 0..CUT);
    let b = two.file("b.wav", 48_000, channels, CUT..WHOLE);
    (one.play(&whole, &[]), two.play(&a, &[&b]))
}

fn loudest(ch: &[f32]) -> f32 {
    ch.iter().fold(0.0, |m, x| m.max(x.abs()))
}

#[test]
fn test_two_halves_are_the_whole_to_the_last_bit() {
    let (whole, halves) = whole_and_halves(2, |_| {});
    assert_eq!(whole[0].len(), WHOLE);
    assert!(loudest(&whole[0]) > 0.3 && loudest(&whole[1]) > 0.3);
    assert!(whole == halves);
}

#[test]
fn test_filters_and_speakers_go_on_through_the_change() {
    // Small speakers and a subwoofer, a quiet room's volume, more bass.
    let (whole, halves) = whole_and_halves(6, |h| {
        let layout = SpeakerLayout::from_preset("5.1").unwrap();
        h.apply_layout(&layout).unwrap();
        h.set_processing(ProcessingConfig {
            volume_db: -10.0,
            tone: ToneSettings {
                enabled: true,
                bass_db: 6.0,
                treble_db: -3.0,
                ..Default::default()
            },
            ..Default::default()
        });
    });
    assert!(whole[..6].iter().all(|ch| loudest(ch) > 0.01));
    assert!(whole == halves);

    // And headphones, whose filters hold several milliseconds.
    let (whole, halves) = whole_and_halves(6, |h| {
        h.set_processing(ProcessingConfig {
            binaural: true,
            ..Default::default()
        });
    });
    assert!(loudest(&whole[0]) > 0.1);
    assert!(whole == halves);
}

#[test]
fn test_a_resampled_recording_goes_on_too() {
    let (one, two) = (rig(), rig());
    // Something at 48 kHz first, so that the outputs run at that.
    let first = |r: &Rig| r.file("first.wav", 48_000, 2, 0..9000);
    let whole = one.file("whole.wav", 44_100, 2, 0..44_100);
    let a = two.file("a.wav", 44_100, 2, 0..CUT);
    let b = two.file("b.wav", 44_100, 2, CUT..44_100);
    let whole = one.play(&first(&one), &[&whole]);
    let halves = two.play(&first(&two), &[&a, &b]);
    assert_eq!(whole[0].len(), 9000 + 48_000);
    assert!(whole == halves);
}

#[test]
fn test_tracks_of_another_kind_follow_without_silence() {
    let r = rig();
    let files = [
        r.file("stereo.wav", 48_000, 2, 0..14_400),
        r.file("mono.wav", 48_000, 1, 0..14_400),
        r.file("hires.wav", 96_000, 2, 0..28_800),
        r.file("cd.wav", 44_100, 2, 0..13_230),
        r.file("surround.wav", 48_000, 6, 0..14_400),
    ];
    let others: Vec<&Path> = files[1..].iter().map(PathBuf::as_path).collect();
    let out = r.play(&files[0], &others);
    // 300 ms each, at the rate of the first.
    assert_eq!(out[0].len(), 5 * 14_400);
    // Never silent for a millisecond. Mono is in the centre.
    for ms in (0..out[0].len()).step_by(48) {
        let level = out.iter().map(|ch| loudest(&ch[ms..ms + 48]));
        assert!(level.fold(0.0, f32::max) > 0.02, "silent at frame {ms}");
    }
    let snap = r.h.snapshot();
    assert_eq!((snap.load_seq, snap.track_ends), (5, 1));
}

#[test]
fn test_what_is_shown_changes_when_it_is_heard() {
    let r = rig();
    let a = r.file("a.wav", 48_000, 2, 0..24_000);
    let b = r.file("b.wav", 48_000, 1, 0..24_000);
    r.h.load(a.clone()).unwrap();
    r.follow_with(&b);
    assert_eq!(r.h.snapshot().next.as_deref(), Some("b"));
    let started = Instant::now();
    r.h.play().unwrap();
    let mut last = (1, 0);
    let mut changed = None;
    while last != (2, 24_000) {
        let snap = r.h.snapshot();
        let now = (snap.load_seq, snap.position);
        assert!(now >= last, "{last:?} and then {now:?}");
        let (file, channels) = if now.0 == 1 { (&a, 2) } else { (&b, 1) };
        assert_eq!(snap.file.as_ref(), Some(file));
        assert_eq!(snap.media.unwrap().channels, channels);
        if now.0 == 2 && changed.is_none() {
            // Not when it was decoded, a tenth of a second before.
            assert!(now.1 < 12_000, "first seen at {}", now.1);
            assert!(started.elapsed() > Duration::from_millis(480));
            changed = Some(snap.followed.unwrap());
            assert_eq!(snap.next, None);
        }
        last = now;
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "stuck at {last:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let followed = changed.unwrap();
    assert_eq!((followed.id.as_str(), followed.load_seq), ("b", 2));
    assert_eq!(followed.track_ends, 0);
    assert!(wait_for(Duration::from_secs(1), || r
        .h
        .snapshot()
        .track_ends
        == 1));
}

/// Wait until the next track is decoded and the one before is still heard.
fn until_it_is_queued(h: &AudioEngineHandle) {
    let queued = || {
        let snap = h.snapshot();
        snap.load_seq == 1 && snap.next.is_some() && snap.remaining.is_none()
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !queued() {
        assert!(Instant::now() < deadline, "the next one never began");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn test_what_is_heard_is_what_a_command_means() {
    let r = rig();
    let a = r.file("a.wav", 48_000, 2, 0..24_000);
    let b = r.file("b.wav", 44_100, 1, 0..22_050);
    let start = || {
        r.h.load(a.clone()).unwrap();
        r.follow_with(&b);
        r.h.play().unwrap();
    };
    start();
    until_it_is_queued(&r.h);
    // Back in the song that is heard, which then plays to its end.
    r.h.seek(12_000);
    assert!(wait_for(Duration::from_secs(1), || r
        .h
        .snapshot()
        .next
        .is_none()));
    let snap = r.h.snapshot();
    assert_eq!((snap.load_seq, snap.file.as_ref()), (1, Some(&a)));
    assert!(
        (12_000..16_000).contains(&snap.position),
        "{}",
        snap.position
    );
    // What comes next can be given again.
    r.follow_with(&b);
    assert!(wait_for(Duration::from_secs(2), || r.h.snapshot().load_seq == 2));
    r.finish();
    assert_eq!(r.h.snapshot().file, Some(b));
}

#[test]
fn test_stop_and_pause_at_the_change() {
    let r = rig();
    let a = r.file("a.wav", 48_000, 2, 0..24_000);
    let b = r.file("b.wav", 48_000, 2, 24_000..48_000);
    r.h.load(a.clone()).unwrap();
    r.follow_with(&b);
    r.h.play().unwrap();
    until_it_is_queued(&r.h);
    r.h.pause();
    assert!(wait_for(Duration::from_secs(1), || {
        r.h.snapshot().state == PlayState::Paused
    }));
    let snap = r.h.snapshot();
    assert!(snap.load_seq == 1 && snap.position > 18_000);
    // Not a second change while one is on its way.
    let next = Next::open("c".into(), a.clone()).unwrap();
    assert!(r.h.set_next(Some(next)).is_err());
    r.h.play().unwrap();
    assert!(wait_for(Duration::from_secs(1), || r.h.snapshot().load_seq == 2));

    r.h.load(a.clone()).unwrap();
    r.follow_with(&b);
    r.h.play().unwrap();
    let queued = || r.h.snapshot().remaining.is_none();
    assert!(wait_for(Duration::from_secs(2), queued));
    r.h.stop();
    assert!(wait_for(Duration::from_secs(1), || r.h.snapshot().position == 0));
    assert_eq!(r.h.snapshot().file, Some(a));
}

#[test]
fn test_what_cannot_follow_is_refused() {
    let r = rig();
    let a = r.file("a.wav", 22_050, 1, 0..11_025);
    let b = r.file("b.wav", 48_000, 2, 0..4800);
    let next = |path: &Path| Some(Next::open("next".into(), path.to_path_buf()).unwrap());
    assert!(r.h.set_next(next(&b)).is_err(), "nothing plays");
    r.h.load(a.clone()).unwrap();
    // It would lose its treble.
    assert!(r.h.set_next(next(&b)).is_err());
    assert_eq!(r.h.snapshot().next, None);
    r.h.set_next(next(&a)).unwrap();
    r.h.set_next(None).unwrap();
    assert_eq!(r.h.snapshot().next, None);
    r.h.play().unwrap();
    let ended = || r.h.snapshot().state == PlayState::Stopped;
    assert!(wait_for(Duration::from_secs(3), ended));
    assert!(r.h.set_next(next(&a)).is_err(), "too late");
    assert_eq!(r.h.snapshot().load_seq, 1);

    // Loading something else takes it back.
    r.h.load(a.clone()).unwrap();
    r.h.set_next(next(&a)).unwrap();
    r.h.load(b).unwrap();
    assert_eq!(r.h.snapshot().next, None);
}

/// The level goes on from where it is: a new title's loudness is found again
/// without a jump.
#[test]
fn test_loudness_glides_into_the_next_title() {
    let r = rig();
    let path = |name: &str| r.dir.path().join(name);
    write_signal(&path("loud.wav"), 9, 96_000, |i| {
        if i % 96 < 48 {
            0.5
        } else {
            -0.5
        }
    });
    write_signal(&path("quiet.wav"), 9, 96_000, |i| {
        if i % 96 < 48 {
            0.1
        } else {
            -0.1
        }
    });
    r.h.apply_layout(&layout_of(&["FL", "FR"])).unwrap();
    r.h.set_processing(ProcessingConfig {
        loudness: Some(LoudnessSetting::StreamingMusic),
        ..Default::default()
    });
    let out = r.play(&path("loud.wav"), &[&path("quiet.wav")]);
    let level = |ms: usize| {
        out[0][ms * 48..(ms + 2) * 48]
            .iter()
            .fold(0f32, |m, x| m.max(x.abs()))
    };
    let (before, after, later) = (level(1990), level(2002), level(3900));
    assert!((before / after - 5.0).abs() < 0.3, "{before} then {after}");
    assert!(later > 1.5 * after, "{after} stays at {later}");
}

/// Immersive files are rendered for the room before they begin.
#[test]
fn test_iamf_follows_iamf() {
    let r = rig();
    r.h.apply_layout(&SpeakerLayout::from_preset("5.1").unwrap())
        .unwrap();
    let paths = ["one.iamf", "two.iamf"].map(|name| r.dir.path().join(name));
    for path in &paths {
        std::fs::write(path, iamf_writer::object(0, 0, 24_000)).unwrap();
    }
    let stereo = r.file("stereo.wav", 48_000, 2, 0..14_400);
    let out = r.play(&paths[0], &[&paths[1], &stereo]);
    let shown = r.h.snapshot().media.unwrap();
    assert_eq!((shown.channels, shown.iamf), (2, None));
    assert_eq!(out[0].len(), 2 * 24_000 + 14_400);
    for ms in (0..out[0].len() - 48).step_by(48) {
        let level = out.iter().map(|ch| loudest(&ch[ms..ms + 48]));
        assert!(level.fold(0.0, f32::max) > 0.005, "silent at frame {ms}");
    }
}
