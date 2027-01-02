// SPDX-License-Identifier: Apache-2.0

//! Engine tests with null sinks: transport, routing, test tone.

use super::*;
use std::path::Path;

fn write_sine(path: &Path, channels: u16, seconds: f32, amp: f32) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    let frames = (48000.0 * seconds) as usize;
    for i in 0..frames {
        let s = amp * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        for _ in 0..channels {
            w.write_sample(s).unwrap();
        }
    }
    w.finalize().unwrap();
}

pub(super) fn wait_for(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cond()
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

fn route(speaker: &str, sink: &str, channel: usize) -> Route {
    Route {
        speaker_id: speaker.into(),
        sink_id: sink.into(),
        channel,
        trim_db: 0.0,
        delay_ms: 0.0,
        peq: Vec::new(),
    }
}

#[test]
fn test_play_without_file_errors() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    assert!(engine.handle().play().is_err());
}

#[test]
fn test_load_play_advances_and_meters() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 2.0, 10f32.powf(-20.0 / 20.0));

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let info = h.load(path).unwrap();
    assert_eq!(info.total_frames, Some(96_000));
    assert_eq!(h.snapshot().state, PlayState::Stopped);
    assert_eq!(h.snapshot().output_name.as_deref(), Some("null"));

    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let snap = h.snapshot();
    assert_eq!(snap.state, PlayState::Playing);
    assert!(
        (4_800..=28_800).contains(&snap.position),
        "position {}",
        snap.position
    );
    let out = snap.output_levels[0];
    assert!((out.peak_db - -20.0).abs() < 0.5, "peak {}", out.peak_db);
    assert!(!snap.clipped);
    assert_eq!(snap.sinks.len(), 1);
    assert!(snap.sinks[0].master);
}

#[test]
fn test_pause_holds_and_seek_moves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 3.0, 0.1);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(150));

    h.pause();
    assert!(wait_for(Duration::from_secs(1), || h.snapshot().state
        == PlayState::Paused));
    let held = h.snapshot().position;
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(h.snapshot().position, held);

    h.seek(96_000);
    assert!(wait_for(Duration::from_secs(1), || h.snapshot().position == 96_000));
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(h.snapshot().position > 96_000);
}

#[test]
fn test_plays_to_end_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("short.wav");
    write_sine(&path, 2, 0.5, 0.1);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(3), || h.snapshot().state
        == PlayState::Stopped));
    let snap = h.snapshot();
    assert_eq!(snap.position, 24_000);
    assert_eq!(snap.underruns, 0, "underruns {}", snap.underruns);

    // Play after the end restarts from the top.
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let snap = h.snapshot();
    assert_eq!(snap.state, PlayState::Playing);
    assert!(snap.position < 24_000);
}

#[test]
fn test_stop_rewinds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 2.0, 0.1);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(150));
    h.stop();
    assert!(wait_for(Duration::from_secs(1), || {
        let s = h.snapshot();
        s.state == PlayState::Stopped && s.position == 0
    }));
    assert!(h.snapshot().output_levels.is_empty());
}

/// Whoever asked for something that is refused gets the reason. It is no
/// problem with playing, so the status doesn't keep it.
#[test]
fn test_refused_requests_are_no_playback_error() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    assert!(h.play().is_err()); // nothing is loaded
    assert!(h.set_zones(vec!["null".into()]).is_err()); // not a zone
    assert!(h.set_default_sink("nowhere".into()).is_err());
    assert!(h.set_routing(vec![route("FL", "null", 0)]).is_err()); // no layout
    assert!(h.test_tone(Some("nobody".into())).is_err());
    assert_eq!(h.snapshot().last_error, None);
}

#[test]
fn test_load_bad_file_keeps_previous() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("tone.wav");
    write_sine(&good, 2, 0.5, 0.1);
    let bad = dir.path().join("bad.wav");
    std::fs::write(&bad, b"nope").unwrap();

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(good.clone()).unwrap();
    assert!(h.load(bad).is_err());
    let snap = h.snapshot();
    assert_eq!(snap.file, Some(good));
    assert!(snap.last_error.is_some());
}

#[test]
fn test_manual_routing_maps_channels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("six.wav");
    write_sine(&path, 6, 2.0, 10f32.powf(-20.0 / 20.0));

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_layout(ids(&["FL", "FR", "C", "LFE", "SL", "SR"]))
        .unwrap();
    // Only SL, on channel 7 of an 8-channel sink, trimmed by 6 dB.
    let mut sl = route("SL", "null:8", 7);
    sl.trim_db = -6.0;
    h.set_routing(vec![sl]).unwrap();
    h.load(path).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(250));

    let snap = h.snapshot();
    assert_eq!(snap.output_name.as_deref(), Some("null:8"));
    assert_eq!(snap.output_levels.len(), 8);
    assert!((snap.output_levels[7].peak_db - -26.0).abs() < 0.5);
    assert!(snap.output_levels[..7].iter().all(|l| l.peak_db == -120.0));
    let sl = snap
        .speaker_levels
        .iter()
        .find(|l| l.speaker_id == "SL")
        .unwrap();
    assert!((sl.levels.peak_db - -26.0).abs() < 0.5);
    assert_eq!(snap.underruns, 0);
}

#[test]
fn test_routing_change_while_playing_keeps_position() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 3.0, 0.1);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_layout(ids(&["FL", "FR"])).unwrap();
    h.load(path).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let before = h.snapshot().position;

    h.set_routing(vec![route("FL", "null:4", 2), route("FR", "null:4", 3)])
        .unwrap();
    std::thread::sleep(Duration::from_millis(150));
    let snap = h.snapshot();
    assert_eq!(snap.output_name.as_deref(), Some("null:4"));
    assert_eq!(snap.state, PlayState::Playing);
    assert!(
        snap.position >= before && snap.position < before + 24_000,
        "{before} -> {}",
        snap.position
    );
    assert!(snap.output_levels[2].peak_db > -30.0);
    assert_eq!(snap.output_levels[0].peak_db, -120.0);

    // Back to auto routing.
    h.set_routing(vec![]).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(h.snapshot().output_name.as_deref(), Some("null"));
}

#[test]
fn test_routing_rejects_invalid() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    assert!(matches!(
        h.set_routing(vec![route("FL", "null", 0)]),
        Err(ControlError::Conflict(_))
    ));
    h.set_layout(ids(&["FL"])).unwrap();
    for bad in [
        route("XX", "null", 0),
        route("FL", "nope", 0),
        route("FL", "null", 5),
    ] {
        assert!(matches!(
            h.set_routing(vec![bad]),
            Err(ControlError::Invalid(_))
        ));
    }
    assert!(h.snapshot().routes.is_empty());
}

#[test]
fn test_layout_change_drops_routes() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_layout(ids(&["L", "R"])).unwrap();
    h.set_routing(vec![route("L", "null", 0), route("R", "null", 1)])
        .unwrap();
    h.set_layout(ids(&["L", "C"])).unwrap();
    let snap = h.snapshot();
    assert_eq!(snap.routes.len(), 1);
    assert_eq!(snap.routes[0].speaker_id, "L");
}

#[test]
fn test_tone_reaches_one_speaker() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_layout(ids(&["FL", "FR", "C"])).unwrap();
    h.set_routing(vec![
        route("FL", "null:4", 0),
        route("FR", "null:4", 1),
        route("C", "null:4", 3),
    ])
    .unwrap();

    assert!(matches!(
        h.test_tone(Some("XX".into())),
        Err(ControlError::NotFound(_))
    ));
    h.test_tone(Some("C".into())).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let snap = h.snapshot();
    assert_eq!(snap.test_tone.as_deref(), Some("C"));
    assert!((snap.output_levels[3].peak_db - -20.0).abs() < 0.5);
    for (ch, level) in snap.output_levels.iter().take(3).enumerate() {
        assert_eq!(level.peak_db, -120.0, "channel {ch}");
    }
    assert_eq!(snap.underruns, 0);

    h.test_tone(None).unwrap();
    let snap = h.snapshot();
    assert_eq!(snap.test_tone, None);
    assert!(snap.output_levels.is_empty());
}

/// A subwoofer hardly plays the 1 kHz of the other speakers.
#[test]
fn test_tone_on_a_subwoofer_is_low() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    for (speaker, channel, hz) in [("C", 2, 1000), ("LFE", 3, 50)] {
        let tap: OutputTap = Default::default();
        h.set_tap(Some(tap.clone()));
        h.test_tone(Some(speaker.into())).unwrap();
        assert!(wait_for(Duration::from_secs(3), || tapped(&tap, "null:6")
            .get(channel)
            .is_some_and(|c| c.len() >= 9600)));
        h.test_tone(None).unwrap();
        let tone = &tapped(&tap, "null:6")[channel][..9600];
        let rising = tone.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        let measured = rising.count() as i32 * 5;
        assert!((measured - hz).abs() <= 5, "{speaker}: {measured} Hz");
    }
}

#[test]
fn test_tone_refused_while_playing_and_restores_position() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 3.0, 0.1);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_layout(ids(&["FL", "FR"])).unwrap();
    h.load(path).unwrap();
    h.play().unwrap();
    assert!(matches!(
        h.test_tone(Some("FL".into())),
        Err(ControlError::Conflict(_))
    ));

    h.pause();
    assert!(wait_for(Duration::from_secs(1), || h.snapshot().state
        == PlayState::Paused));
    let held = h.snapshot().position;
    h.test_tone(Some("FR".into())).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(h.snapshot().position, held);
    h.test_tone(None).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(h.snapshot().position, held);
    assert_eq!(h.snapshot().state, PlayState::Paused);
}

#[test]
fn test_default_sink_switch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 1.0, 0.1);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    assert!(matches!(
        h.set_default_sink("nope".into()),
        Err(ControlError::NotFound(_))
    ));
    h.set_default_sink("null:6".into()).unwrap();
    let snap = h.snapshot();
    assert_eq!(snap.default_sink.as_deref(), Some("null:6"));
    assert_eq!(snap.output_name.as_deref(), Some("null:6"));
}

#[test]
fn test_playback_follows_the_timeline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 3.0, 0.1);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    assert_eq!(h.snapshot().timeline_error_ms, None);

    h.play().unwrap();
    // Sample the error a few times; the null sink consumes every 5 ms.
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(100));
        let err = h
            .snapshot()
            .timeline_error_ms
            .expect("timeline while playing");
        assert!(err.abs() < 25.0, "timeline error {err} ms");
    }
    let sink = &h.snapshot().sinks[0];
    assert_eq!(sink.device_latency_ms, 0.0);
    let stages: Vec<&str> = sink.latency.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(stages, ["block", "queue", "device"]);
    assert!(sink.total_latency_ms > 20.0, "{}", sink.total_latency_ms);

    h.pause();
    assert!(wait_for(Duration::from_secs(1), || h
        .snapshot()
        .timeline_error_ms
        .is_none()));

    // A fresh run gets a fresh timeline.
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let err = h.snapshot().timeline_error_ms.unwrap();
    assert!(err.abs() < 25.0, "after resume: {err} ms");
}

/// A device that never plays: the test says which frame is heard when.
struct FakeDevice {
    info: audio_ninja::sink::SinkInfo,
    shared: std::sync::Arc<audio_ninja::sink::SinkShared>,
}

impl audio_ninja::sink::SpeakerSink for FakeDevice {
    fn info(&self) -> &audio_ninja::sink::SinkInfo {
        &self.info
    }
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn shared(&self) -> &std::sync::Arc<audio_ninja::sink::SinkShared> {
        &self.shared
    }
    fn queued_frames(&self) -> usize {
        0
    }
    fn free_frames(&self) -> usize {
        48_000
    }
    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        samples.len()
    }
}

#[test]
fn test_outputs_follow_a_drifting_device() {
    use audio_ninja::clock::{MediaTimeline, MonotonicClock};
    use audio_ninja::sink::{time_origin, SinkShared, SpeakerSink};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    const RATE: f64 = 48_000.0;
    let mut info = audio_ninja::sink::list_sinks()[0].clone();
    info.id = "fake".into();
    info.channels = 1;
    let shared = Arc::new(SinkShared::default());
    let sink: Box<dyn SpeakerSink> = Box::new(FakeDevice {
        info,
        shared: shared.clone(),
    });
    let mut o = Outputs {
        sinks: vec![sink],
        rate: 48_000,
        router: None,
        blocks: Vec::new(),
        routed: 1,
        zone_mix: audio_ninja::router::ZoneDownmix::new(&[]),
        zone_block: audio_ninja::AudioBlock::silence(0, 0, 48_000),
        zone_limiter: Default::default(),
        listeners: Listeners::default(),
        timeline: Some(MediaTimeline::new(0, 48_000)),
        emitted: 0,
        run_start: Vec::new(),
        aligned: Vec::new(),
        drift_ms: Vec::new(),
        slipped: Vec::new(),
        steady: false,
        next_drift_ns: 0,
        start: StartPlan::default(),
        started_lead_ns: 0,
        awaited: false,
        emptied_ns: None,
    };
    o.begin_run();
    shared.running.store(true, Ordering::Release);

    let clock = MonotonicClock::new();
    let origin = clock.ns_at(time_origin());
    // The device's clock runs 100 ppm slow: 4.8 frames a second behind.
    // Skips (+) add to the frames it has played, repeats (−) take away.
    let mut offset = 0i64;
    let mut worst_late = 0.0f64;
    for step in 1..=600 {
        let t = step as i64 * 100_000_000; // 60 s in 100 ms steps
        offset += shared.align_frames.swap(0, Ordering::AcqRel);
        let frame = (t as f64 * 1e-9 * RATE * (1.0 - 100e-6)) as i64 + offset;
        shared
            .heard_frame
            .store(frame.max(0) as u64, Ordering::Relaxed);
        shared.heard_at_ns.store(t - origin, Ordering::Release);
        o.next_drift_ns = 0;
        o.align(&clock);
        if step > 50 {
            let err = o.sink_timeline_error_ms(0, &clock).unwrap();
            worst_late = worst_late.max(err.abs());
        }
    }
    // 60 s at 100 ppm is 6 ms (288 frames) of drift: all taken out by
    // slips, never more than 0.5 ms off once settled.
    let slipped = o.slipped[0];
    assert!((270..=300).contains(&slipped), "slipped {slipped}");
    assert!(worst_late < 0.5, "worst {worst_late} ms");
    assert_eq!(o.status(&clock)[0].slipped_frames, slipped);

    // While speakers are measured against each other, nothing slips.
    o.steady = true;
    for step in 601..=700 {
        let t = step as i64 * 100_000_000;
        let frame = (t as f64 * 1e-9 * RATE * (1.0 - 100e-6)) as i64 + offset;
        shared.heard_frame.store(frame as u64, Ordering::Relaxed);
        shared.heard_at_ns.store(t - origin, Ordering::Release);
        o.next_drift_ns = 0;
        o.align(&clock);
    }
    assert_eq!(o.slipped[0], slipped);
}

#[test]
fn test_live_input_plays_through_the_engine() {
    use audio_ninja::live;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;

    // A fake capture: a 440 Hz stereo tone pushed in real time.
    let (mut writer, input) = live::channel("test input", 48_000, 2, 30);
    let alive = Arc::new(AtomicBool::new(true));
    // How long threads slept past their time, µs, by tens of ms at a time on
    // some shared CI runners (macOS above all). The outputs can run dry
    // meanwhile, and what they then lack waits in the input from there on.
    let paused = Arc::new(AtomicU64::new(0));
    let feeding = {
        let (alive, paused) = (alive.clone(), paused.clone());
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut woke = start;
            let mut sent = 0usize;
            while alive.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
                let gap = woke.elapsed();
                woke += gap;
                if gap > Duration::from_millis(20) {
                    paused.fetch_add(gap.as_micros() as u64, Ordering::AcqRel);
                }
                let due = (start.elapsed().as_secs_f64() * 48_000.0) as usize;
                let chunk: Vec<f32> = (sent..due)
                    .flat_map(|i| {
                        let v = (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.5;
                        [v, v]
                    })
                    .collect();
                writer.push(&chunk, 2, |x| x);
                sent = due;
            }
        })
    };

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let media = h.load_live(input).unwrap();
    assert_eq!(media.total_frames, None);
    assert_eq!(media.codec, "live");
    let snap = h.snapshot();
    assert_eq!(snap.file, None);
    assert_eq!(snap.live.as_ref().unwrap().device, "test input");

    // Time overslept since then, ms: 0 on a computer that keeps up.
    let overslept_ms = |since: u64| {
        // A sleep that just ended is noted when the feeder wakes.
        std::thread::sleep(Duration::from_millis(20));
        (paused.load(Ordering::Acquire) - since) as f64 / 1000.0
    };
    let before = paused.load(Ordering::Acquire);
    h.play().unwrap();
    assert!(
        wait_for(Duration::from_secs(2), || h
            .snapshot()
            .output_levels
            .first()
            .is_some_and(|l| l.peak_db > -10.0)),
        "the tone reaches the output"
    );
    let p1 = h.snapshot().position;
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        wait_for(Duration::from_secs(2), || h.snapshot().position
            > p1 + 9_600),
        "{p1} → {}",
        h.snapshot().position
    );
    let snap = h.snapshot();
    assert_eq!(snap.state, PlayState::Playing);
    let live = snap.live.unwrap();
    let overslept = overslept_ms(before);
    assert!(
        live.stats.backlog_ms < 100.0 + overslept,
        "{live:?}, overslept {overslept} ms"
    );
    if overslept == 0.0 {
        assert_eq!(live.stats.underflows, 0, "{live:?}");
        assert_eq!(snap.underruns, 0, "the outputs never ran dry");
    }
    assert_eq!(live.stats.error, None);

    // Seeking a live input is refused; playback carries on.
    h.seek(0);
    assert!(wait_for(Duration::from_secs(1), || h
        .snapshot()
        .last_error
        .is_some_and(|e| e.contains("live"))));
    assert_eq!(h.snapshot().state, PlayState::Playing);

    // Stop and play again: it picks up at the target latency.
    h.stop();
    std::thread::sleep(Duration::from_millis(200));
    let before = paused.load(Ordering::Acquire);
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(2), || h
        .snapshot()
        .live
        .is_some_and(|l| l.stats.backlog_ms
            < 100.0 + overslept_ms(before)
            && l.stats.overruns == 0)));

    alive.store(false, Ordering::Release);
    feeding.join().unwrap();
}

/// A live input that hears an output never plays there, whichever comes
/// first; another output is fine.
#[test]
fn test_live_input_never_plays_on_the_output_it_hears() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let hearing = |output: &str| {
        let (_, mut input) = audio_ninja::live::channel("system", 48_000, 2, 10);
        input.set_captures(output);
        input
    };
    let refused = h.load_live(hearing("null")).unwrap_err();
    assert!(refused.contains("choose another output"), "{refused}");
    assert!(h.play().is_err(), "nothing is loaded");

    h.load_live(hearing("null:4")).unwrap();
    h.play().unwrap();
    let refused = h.set_default_sink("null:4".into()).unwrap_err().to_string();
    assert!(refused.contains("null:4"), "{refused}");
    assert_eq!(h.snapshot().output_name.as_deref(), Some("null"));
}

/// Why a live input ended is what the player's status says.
#[test]
fn test_live_input_error_is_shown() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let (writer, input) = audio_ninja::live::channel("system", 48_000, 2, 10);
    h.load_live(input).unwrap();
    writer.fail("the output is gone".into());
    assert!(wait_for(Duration::from_secs(1), || {
        h.snapshot().last_error.as_deref() == Some("the output is gone")
    }));
}

#[test]
fn test_apply_volume_ramps_without_a_jump() {
    let mut block = AudioBlock {
        sample_rate: 48_000,
        channels: vec![vec![1.0; 100]],
    };
    let mut current = 1.0;
    apply_volume(&mut block, &mut current, 0.5);
    let ch = &block.channels[0];
    assert!((ch[0] - 0.995).abs() < 1e-6, "starts near the old gain");
    assert!((ch[99] - 0.5).abs() < 1e-6, "ends at the new gain");
    assert!(ch.windows(2).all(|w| w[1] <= w[0]));
    assert_eq!(current, 0.5);

    // Steady: every sample at the gain.
    let mut block = AudioBlock {
        sample_rate: 48_000,
        channels: vec![vec![1.0; 10]],
    };
    apply_volume(&mut block, &mut current, 0.5);
    assert!(block.channels[0].iter().all(|&x| (x - 0.5).abs() < 1e-6));
}

#[test]
fn test_volume_scales_playback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 3.0, 0.5);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    h.play().unwrap();
    let peak = |h: &AudioEngineHandle| {
        h.snapshot()
            .output_levels
            .first()
            .map_or(-120.0, |l| l.peak_db)
    };
    assert!(wait_for(Duration::from_secs(2), || peak(&h) > -9.0));
    let full = peak(&h);
    h.set_processing(crate::processing::ProcessingConfig {
        volume_db: -20.0,
        ..h.snapshot().processing
    });
    assert!(
        wait_for(Duration::from_secs(2), || (peak(&h) - (full - 20.0)).abs()
            < 1.0),
        "{full} dB at full volume, {} dB at -20",
        peak(&h)
    );
}

/// With loudness on, a volume change once restarted the loudness gain at
/// 0 dB: up to 13 dB louder for a few seconds.
#[test]
fn test_a_volume_change_does_not_restart_loudness() {
    use crate::processing::{LoudnessSetting, ProcessingConfig};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 30.0, 0.5);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_processing(ProcessingConfig {
        loudness: Some(LoudnessSetting::Television),
        ..h.snapshot().processing
    });
    h.load(path).unwrap();
    h.play().unwrap();
    let peak = |h: &AudioEngineHandle| {
        h.snapshot()
            .output_levels
            .first()
            .map_or(-120.0, |l| l.peak_db)
    };
    assert!(wait_for(Duration::from_secs(10), || {
        (-60.0..-18.0).contains(&peak(&h))
    }));
    let before = peak(&h);
    h.set_processing(ProcessingConfig {
        volume_db: -1.0,
        ..h.snapshot().processing
    });
    let until = std::time::Instant::now() + Duration::from_millis(700);
    while std::time::Instant::now() < until {
        let now = peak(&h);
        assert!(now < before + 0.5, "{before} dB, then {now} dB");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn test_volume_set_while_stopped_applies_from_the_first_block() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 1.0, 0.5);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_processing(crate::processing::ProcessingConfig {
        volume_db: -40.0,
        ..h.snapshot().processing
    });
    // Every written sample is already 40 dB down: no ramp from full volume.
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.load(path).unwrap();
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        tap.lock()
            .unwrap()
            .sinks
            .first()
            .is_some_and(|(_, ch)| ch.first().is_some_and(|c| c.len() >= 4096))
    }));
    let data = tap.lock().unwrap();
    let first = &data.sinks[0].1[0][..4096];
    let peak = first.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.0, "audio played");
    assert!(
        peak < 0.5 * 0.0101,
        "a sample played above the volume: {peak}"
    );
}

#[test]
fn test_first_snapshot_is_complete_at_once() {
    // Read before the engine thread has run: the default sink is there.
    for _ in 0..50 {
        let engine = AudioEngine::spawn(OutputKind::Null);
        assert_eq!(
            engine.handle().snapshot().default_sink.as_deref(),
            Some("null")
        );
    }
}

// ===== Layout switches =====

const LEVEL: f32 = 0.5;

/// A file whose every sample is `f(frame)`: with a constant, any jump in
/// the output is the engine's.
pub(super) fn write_signal(path: &Path, channels: u16, frames: usize, f: impl Fn(usize) -> f32) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..frames {
        for _ in 0..channels {
            w.write_sample(f(i)).unwrap();
        }
    }
    w.finalize().unwrap();
}

pub(super) fn layout_of(names: &[&str]) -> SpeakerLayout {
    SpeakerLayout {
        name: names.join(" "),
        based_on: None,
        speakers: super::handle::speakers_by_id(ids(names)),
    }
}

pub(super) fn tapped(tap: &OutputTap, sink: &str) -> Vec<Vec<f32>> {
    let data = tap.lock().unwrap();
    data.sinks
        .iter()
        .find(|(id, _)| id == sink)
        .map(|(_, ch)| ch.clone())
        .unwrap_or_default()
}

fn largest_step(ch: &[f32]) -> f32 {
    ch.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

/// The steepest a 20 ms raised cosine at [`LEVEL`] gets is 0.0008 a frame.
const SMOOTH: f32 = 0.001;

#[test]
fn test_layout_switch_while_playing_does_not_click() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dc.wav");
    // Nine channels are no known layout: they go to the speakers in order,
    // whatever these are.
    write_signal(&path, 9, 48_000 * 3, |_| LEVEL);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let sink = "null:8";
    // FR is delayed by less than the fade, C by more.
    let mut before = vec![
        route("FL", sink, 0),
        route("FR", sink, 1),
        route("C", sink, 2),
    ];
    before[1].delay_ms = 7.0;
    before[2].delay_ms = 50.0;
    h.switch_layout(&layout_of(&["FL", "FR", "C"]), before)
        .unwrap();
    h.load(path).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(300));

    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    std::thread::sleep(Duration::from_millis(100));
    // FL stays wired, C moves to another channel, SL is new and delayed.
    let mut after = vec![
        route("FL", sink, 0),
        route("C", sink, 1),
        route("SL", sink, 5),
    ];
    after[2].delay_ms = 80.0;
    h.switch_layout(&layout_of(&["FL", "C", "SL"]), after.clone())
        .unwrap();
    let snap = h.snapshot();
    assert_eq!(snap.routes, after);
    assert_eq!(snap.layout_speakers, ids(&["FL", "C", "SL"]));
    assert_eq!(snap.state, PlayState::Playing);
    std::thread::sleep(Duration::from_millis(400));
    h.stop();

    let out = tapped(&tap, sink);
    for (i, ch) in out.iter().enumerate() {
        let step = largest_step(ch);
        assert!(step < SMOOTH, "channel {i} steps by {step}");
    }
    for ch in [0, 1, 2] {
        assert!((out[ch][0] - LEVEL).abs() < 1e-3, "{ch} played before");
    }
    for (ch, level) in [(0, LEVEL), (1, LEVEL), (2, 0.0), (5, LEVEL)] {
        let last = *out[ch].last().unwrap();
        assert!((last - level).abs() < 1e-3, "{ch} ends at {last}");
    }
    // A short mute: the kept speaker is back within 65 ms.
    let quiet = out[0].iter().filter(|x| **x < 0.99 * LEVEL).count();
    assert!((900..48 * 65).contains(&quiet), "quiet for {quiet} frames");
    assert_eq!(h.snapshot().underruns, 0);
}

#[test]
fn test_layout_switch_to_other_sinks_carries_on_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ramp.wav");
    // Every sample says which frame of the file it is.
    const FRAMES: usize = 48_000 * 4;
    write_signal(&path, 2, FRAMES, |i| 0.8 * i as f32 / FRAMES as f32);
    let frame_of = |x: f32| (x as f64 * FRAMES as f64 / 0.8).round() as usize;

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.switch_layout(
        &layout_of(&["FL", "FR"]),
        vec![route("FL", "null:8", 0), route("FR", "null:8", 1)],
    )
    .unwrap();
    h.load(path).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    h.switch_layout(
        &layout_of(&["L", "R"]),
        vec![route("L", "null:4", 2), route("R", "null:4", 3)],
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let snap = h.snapshot();
    assert_eq!(snap.output_name.as_deref(), Some("null:4"));
    assert_eq!(snap.state, PlayState::Playing);
    h.stop();

    let old = &tapped(&tap, "null:8")[0];
    let new = &tapped(&tap, "null:4")[2];
    assert!(largest_step(old) < SMOOTH && largest_step(new) < SMOOTH);
    assert!(old.last().unwrap().abs() < 1e-6, "the old sink ends silent");
    assert!(new[0].abs() < 1e-5, "the new sink starts silent");
    // Nothing is skipped or played twice.
    let k = 4000;
    assert_eq!(frame_of(old[k]), k);
    let (got, want) = (frame_of(new[k]), old.len() + k);
    assert!(got.abs_diff(want) <= 1, "frame {got}, not {want}");
}

#[test]
fn test_layout_switch_while_paused_drops_the_old_audio() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dc.wav");
    write_signal(&path, 2, 48_000 * 2, |_| LEVEL);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let wired = |a, b| vec![route("FL", "null:4", a), route("FR", "null:4", b)];
    h.switch_layout(&layout_of(&["FL", "FR"]), wired(0, 1))
        .unwrap();
    h.load(path).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    h.pause();
    assert!(wait_for(Duration::from_secs(1), || h.snapshot().state
        == PlayState::Paused));
    let held = h.snapshot().position;
    h.switch_layout(&layout_of(&["FL", "FR"]), wired(2, 3))
        .unwrap();
    let snap = h.snapshot();
    assert_eq!(snap.state, PlayState::Paused);
    assert_eq!(snap.position, held);
    assert_eq!(snap.sinks[0].queued_frames, 0);
}

#[test]
fn test_refused_layout_switch_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dc.wav");
    write_signal(&path, 2, 48_000 * 3, |_| LEVEL);

    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let routes = vec![route("FL", "null:4", 0), route("FR", "null:4", 1)];
    h.switch_layout(&layout_of(&["FL", "FR"]), routes.clone())
        .unwrap();
    h.load(path).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    for bad in [route("L", "no-such-sink", 0), route("XX", "null:4", 0)] {
        assert!(h.switch_layout(&layout_of(&["L", "R"]), vec![bad]).is_err());
        let snap = h.snapshot();
        assert_eq!(snap.routes, routes);
        assert_eq!(snap.layout_speakers, ids(&["FL", "FR"]));
        assert_eq!(snap.state, PlayState::Playing);
    }
    std::thread::sleep(Duration::from_millis(250));
    let level = h.snapshot().output_levels[0].peak_db;
    assert!((level - -6.02).abs() < 0.1, "plays on at {level} dB");
}

#[test]
fn test_layout_switch_is_refused_during_a_measurement() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.switch_layout(&layout_of(&["FL"]), Vec::new()).unwrap();
    h.play_signal(SignalPlan {
        signal: Arc::new(vec![0.1; 48_000]),
        steps: vec![("FL".into(), 0)],
        total_frames: 48_000,
    })
    .unwrap();
    assert!(matches!(
        h.switch_layout(&layout_of(&["L"]), Vec::new()),
        Err(ControlError::Conflict(_))
    ));
    assert_eq!(h.snapshot().layout_speakers, ids(&["FL"]));
    // Nor may anything else that changes what the microphone hears.
    let conflict = |r| matches!(r, Err(ControlError::Conflict(_)));
    assert!(conflict(h.apply_layout(&layout_of(&["L"]))));
    assert!(conflict(h.set_routing(vec![route("FL", "null", 1)])));
    assert!(conflict(h.set_zones(Vec::new())));
    assert!(conflict(h.set_default_sink("null:6".into())));
    assert_eq!(h.snapshot().layout_speakers, ids(&["FL"]));
    assert!(h.snapshot().measurement.is_some(), "it goes on measuring");
    h.test_tone(None).unwrap();
    h.apply_layout(&layout_of(&["L"])).unwrap();
}

/// A zone would be a second, later copy of the sound in the microphone.
#[test]
fn test_a_stereo_zone_is_silent_during_a_measurement() {
    use audio_ninja::sink::http_stream;
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let hub = http_stream::StreamHub::new(h.clock());
    let _ = http_stream::install(hub);
    let zone = "http:quiet-zone".to_string();
    http_stream::installed()
        .unwrap()
        .add_stream("quiet-zone", 200)
        .unwrap();
    h.apply_layout(&SpeakerLayout::stereo()).unwrap();
    h.set_default_sink("null".into()).unwrap();
    h.set_zones(vec![zone.clone()]).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    let first = h.snapshot().layout_speakers[0].clone();
    h.play_signal(SignalPlan {
        signal: Arc::new(vec![0.1; 48_000]),
        steps: vec![(first.clone(), 0)],
        total_frames: 48_000,
    })
    .unwrap();
    let peak = |sink: &str| {
        let channels = tapped(&tap, sink);
        let all = channels.iter().flatten();
        all.fold(0f32, |m, x| m.max(x.abs()))
    };
    let long_enough = |sink: &str| {
        let channels = tapped(&tap, sink);
        channels.first().is_some_and(|c| c.len() > 16_384)
    };
    assert!(wait_for(Duration::from_secs(3), || long_enough(&zone)));
    assert!(peak("null") > 0.05, "the speaker is measured");
    assert_eq!(peak(&zone), 0.0);

    // The test tone is for finding a speaker: that one plays there too.
    h.test_tone(Some(first)).unwrap();
    assert!(wait_for(Duration::from_secs(3), || peak(&zone) > 0.02));
}

// ===== Rendering by position =====

/// A file whose channel `c` holds the constant `level(c)`.
fn write_levels(path: &Path, channels: u16, level: impl Fn(usize) -> f32) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..48_000 {
        for c in 0..usize::from(channels) {
            w.write_sample(level(c)).unwrap();
        }
    }
    w.finalize().unwrap();
}

/// The first `n` samples written to each channel of the master sink.
fn first_samples(h: &AudioEngineHandle, n: usize) -> Vec<Vec<f32>> {
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    let got = |tap: &OutputTap| {
        let data = tap.lock().unwrap();
        let (_, channels) = data.sinks.first()?;
        (channels.first()?.len() >= n).then(|| channels.iter().map(|c| c[..n].to_vec()).collect())
    };
    assert!(wait_for(Duration::from_secs(2), || got(&tap).is_some()));
    h.set_tap(None);
    got(&tap).unwrap()
}

fn assert_levels(channels: &[Vec<f32>], want: &[f32]) {
    assert_eq!(channels.len(), want.len());
    for (i, (ch, w)) in channels.iter().zip(want).enumerate() {
        assert!(
            ch.iter().all(|x| (x - w).abs() < 1e-4),
            "channel {i} is {}, not {w}",
            ch[0]
        );
    }
}

/// A 7.1 WAV has its back channels before its side channels; the layout has
/// the sides first. Each plays where it belongs, in auto and manual mode.
#[test]
fn test_channels_go_to_speakers_by_position() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("7.1.wav");
    write_levels(&path, 8, |c| 0.01 * (c + 1) as f32);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let layout = audio_ninja::SpeakerLayout::surround_7_1();
    h.apply_layout(&layout).unwrap();
    h.set_default_sink("null:8".into()).unwrap();
    let info = h.load(path.clone()).unwrap();
    assert_eq!(info.channel_labels[4].to_string(), "M+135");
    // A 7.1 device has the file's order; its meters go by speaker.
    let mut wave: Vec<f32> = (1..=8).map(|c| 0.01 * c as f32).collect();
    let lfe = 0.04 * 10f32.powf(0.5); // +10 dB
    wave[3] = lfe;
    assert_levels(&first_samples(&h, 2048), &wave);
    let level = |id: &str| {
        let snap = h.snapshot();
        let found = snap.speaker_levels.iter().find(|l| l.speaker_id == id);
        10f32.powf(found.unwrap().levels.peak_db / 20.0)
    };
    assert!((level("SL") - 0.07).abs() < 1e-3 && (level("RL") - 0.05).abs() < 1e-3);
    // So does its test tone.
    h.stop();
    h.test_tone(Some("SL".into())).unwrap();
    assert!(wait_for(Duration::from_secs(2), || h
        .snapshot()
        .output_levels
        .get(6)
        .is_some_and(|l| l.peak_db > -21.0)));
    assert_eq!(h.snapshot().output_levels[4].peak_db, -120.0);
    h.test_tone(None).unwrap();

    h.stop();
    let routes = layout
        .ids()
        .iter()
        .enumerate()
        .map(|(i, id)| route(id, "null:8", i))
        .collect();
    h.set_routing(routes).unwrap();
    // Wired in layout order: the sides (the file's last two) come first.
    let want = [0.01, 0.02, 0.03, lfe, 0.07, 0.08, 0.05, 0.06];
    assert_levels(&first_samples(&h, 2048), &want);
}

/// Surround outputs on Linux open in stereo until more is asked for, and have
/// the first surrounds before the centre and the LFE.
#[test]
fn test_a_surround_output_on_linux_plays_every_speaker_in_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let boost = 10f32.powf(0.5); // the LFE's +10 dB
    let level = |c: usize| 0.01 * (c + 1) as f32;
    let five = [0.01, 0.02, 0.05, 0.06, 0.03, 0.04 * boost];
    let seven = [0.01, 0.02, 0.05, 0.06, 0.03, 0.04 * boost, 0.07, 0.08];
    let cases: [(&str, SpeakerLayout, &[f32]); 2] = [
        ("null:6:alsa", SpeakerLayout::surround_5_1(), &five),
        ("null:8:alsa", SpeakerLayout::surround_7_1(), &seven),
    ];
    for (sink, layout, want) in cases {
        let path = dir.path().join("surround.wav");
        write_levels(&path, want.len() as u16, level);
        // The layout comes after the output is open, as in the first setup.
        h.apply_layout(&SpeakerLayout::stereo()).unwrap();
        h.set_default_sink(sink.into()).unwrap();
        h.load(path).unwrap();
        assert_eq!(h.snapshot().sinks[0].channels, 2);
        h.apply_layout(&layout).unwrap();
        assert_levels(&first_samples(&h, 2048), want);

        // The meters go by speaker, and each test tone plays on its own.
        let centre = |snap: &EngineSnapshot| {
            let found = snap.speaker_levels.iter().find(|l| l.speaker_id == "C");
            10f32.powf(found.unwrap().levels.peak_db / 20.0)
        };
        assert!((centre(&h.snapshot()) - 0.03).abs() < 1e-3);
        h.stop();
        h.test_tone(Some("LFE".into())).unwrap();
        assert!(wait_for(Duration::from_secs(2), || h
            .snapshot()
            .output_levels
            .get(5)
            .is_some_and(|l| l.peak_db > -21.0)));
        assert_eq!(h.snapshot().output_levels[3].peak_db, -120.0);
        h.test_tone(None).unwrap();
        h.stop();
    }
}

/// Routes name the output's own channels, so wiring from before the daemon
/// knew the order of ALSA's plays where it did.
#[test]
fn test_wiring_by_hand_keeps_its_channels_on_linux() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("5.1.wav");
    write_levels(&path, 6, |c| 0.01 * (c + 1) as f32);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let layout = SpeakerLayout::surround_5_1();
    h.apply_layout(&layout).unwrap();
    let sink = "null:6:alsa";
    let swapped = [0, 1, 4, 5, 2, 3];
    let wired = layout.ids().into_iter().zip(swapped);
    h.set_routing(wired.map(|(id, c)| route(&id, sink, c)).collect())
        .unwrap();
    h.load(path).unwrap();
    let lfe = 0.04 * 10f32.powf(0.5);
    let want = [0.01, 0.02, 0.05, 0.06, 0.03, lfe];
    assert_levels(&first_samples(&h, 2048), &want);
}

/// A sound server or a sleeping card can take a second or two before it asks
/// for the first audio. The music waits for it, or it would be late for good.
#[test]
fn test_an_output_that_wakes_up_late_plays_on_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_levels(&path, 2, |_| 0.1);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_default_sink("null:2:late".into()).unwrap();
    h.load(path).unwrap();
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(3), || h
        .snapshot()
        .timeline_error_ms
        .is_some()));
    std::thread::sleep(Duration::from_millis(100));
    let snap = h.snapshot();
    let error = snap.timeline_error_ms.unwrap();
    assert!(error.abs() < 50.0, "{error} ms off");
    assert_eq!(snap.underruns, 0);
}

/// The sink plays only two of the layout's six speakers: they get the rest.
#[test]
fn test_auto_routing_folds_onto_the_speakers_the_sink_has() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("5.1.wav");
    // Only the centre and the left surround.
    write_levels(&path, 6, |c| match c {
        2 => 0.1,
        4 => 0.2,
        _ => 0.0,
    });
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let half = 0.1 * std::f32::consts::FRAC_1_SQRT_2;
    // The same with a layout as without one.
    h.load(path).unwrap();
    assert_levels(&first_samples(&h, 2048), &[half + 0.2, half]);
    h.stop();
    h.apply_layout(&audio_ninja::SpeakerLayout::surround_5_1())
        .unwrap();
    assert_levels(&first_samples(&h, 2048), &[half + 0.2, half]);
}

/// The limiter works on the folded channels, so folding cannot clip.
#[test]
fn test_a_loud_surround_file_does_not_clip_in_stereo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loud.wav");
    write_sine(&path, 8, 1.0, 0.9);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    for ch in first_samples(&h, 8192) {
        let peak = ch.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!((0.5..0.75).contains(&peak), "peak {peak}, 3 dB headroom");
    }
}

#[test]
fn test_spread_fills_the_room_with_stereo() {
    use audio_ninja::spatial::Spread;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stereo.wav");
    write_levels(&path, 2, |c| if c == 0 { 0.1 } else { 0.0 });
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&audio_ninja::SpeakerLayout::surround_5_1())
        .unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    h.load(path).unwrap();
    assert_levels(&first_samples(&h, 2048), &[0.1, 0.0, 0.0, 0.0, 0.0, 0.0]);

    h.stop();
    h.set_processing(crate::processing::ProcessingConfig {
        spread: Spread::Fill,
        ..h.snapshot().processing
    });
    // Past the block the change glides over.
    let out = first_samples(&h, 4096);
    let end: Vec<f32> = out.iter().map(|c| c[4095]).collect();
    assert!(end[0] > end[4] && end[4] > 0.0 && end[2] > 0.0, "{end:?}");
    assert_eq!((end[1], end[3], end[5]), (0.0, 0.0, 0.0), "{end:?}");
    let energy: f32 = end.iter().map(|x| x * x).sum();
    assert!((energy.sqrt() - 0.1).abs() < 1e-4, "same loudness: {end:?}");
}

/// Moving a speaker keeps its id and its wiring, and is heard, without a
/// click.
#[test]
fn test_moving_a_speaker_while_playing_moves_the_sound() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("7.1.wav");
    // Only the left back channel (135 degrees).
    write_levels(&path, 8, |c| if c == 4 { LEVEL } else { 0.0 });
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let mut layout = SpeakerLayout::surround_5_1();
    layout.speakers[4].label = None;
    layout.speakers[4].azimuth = -135.0;
    let routes: Vec<Route> = layout
        .ids()
        .iter()
        .enumerate()
        .map(|(i, id)| route(id, "null:6", i))
        .collect();
    h.switch_layout(&layout, routes.clone()).unwrap();
    h.load(path).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(200));

    // The surround moves to the side: the back channel is now shared.
    layout.speakers[4].azimuth = -90.0;
    h.switch_layout(&layout, routes.clone()).unwrap();
    std::thread::sleep(Duration::from_millis(250));
    let out = tapped(&tap, "null:6");
    let (left, right) = (&out[4], &out[5]);
    assert!((left[0] - LEVEL).abs() < 1e-3 && right[0] == 0.0);
    let (l, r) = (*left.last().unwrap(), *right.last().unwrap());
    assert!(l > r && r > 0.1 * LEVEL, "{l} left, {r} right");
    assert!((l.hypot(r) - LEVEL).abs() < 1e-3, "same energy");
    assert!(largest_step(left) < SMOOTH && largest_step(right) < SMOOTH);

    // A new name changes nothing in the sound: not even a mute.
    let played = left.len();
    layout.speakers[4].name = "Sofa".into();
    h.switch_layout(&layout, routes).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    h.stop();
    let left = &tapped(&tap, "null:6")[4];
    assert!(left[played..].iter().all(|x| (x - l).abs() < 1e-3));
}

// ===== Bass management =====

use audio_ninja::bass::{BassSettings, SpeakerBass, SpeakerSize};

fn small(ids: &[&str]) -> BassSettings {
    BassSettings {
        speakers: ids
            .iter()
            .map(|id| SpeakerBass {
                speaker_id: id.to_string(),
                size: SpeakerSize::Small,
                crossover_hz: 80.0,
            })
            .collect(),
        ..Default::default()
    }
}

/// A 5.1 file with `hz` on the channels where `amp` is not 0.
fn write_tones(path: &Path, hz: f32, amp: [f32; 6]) {
    let spec = hound::WavSpec {
        channels: 6,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..48_000 {
        let x = (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin();
        amp.iter().for_each(|a| w.write_sample(a * x).unwrap());
    }
    w.finalize().unwrap();
}

/// Peaks once the filters have settled.
fn peaks(h: &AudioEngineHandle) -> Vec<f32> {
    let n = 16_384;
    first_samples(h, n)
        .iter()
        .map(|c| c[n / 2..].iter().fold(0f32, |m, x| m.max(x.abs())))
        .collect()
}

fn assert_peaks(h: &AudioEngineHandle, want: &[f32]) {
    let got = peaks(h);
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 0.02 * w.max(0.05), "{got:?}, not {want:?}");
    }
}

fn wires(speakers: &[(&str, usize)]) -> Vec<Route> {
    speakers
        .iter()
        .map(|(s, c)| route(s, "null:8", *c))
        .collect()
}

const TEN_DB: f32 = 3.162;

#[test]
fn test_lfe_plays_10_db_up_with_a_layout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lfe.wav");
    write_tones(&path, 40.0, [0.0, 0.0, 0.0, 0.1, 0.0, 0.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_default_sink("null:6".into()).unwrap();
    h.load(path).unwrap();
    // Without a layout the channels go out as they are: what is connected
    // (an AV receiver, say) knows what to do with them.
    assert_peaks(&h, &[0.0, 0.0, 0.0, 0.1, 0.0, 0.0]);
    assert!(h.snapshot().bass.plays_on.is_empty());
    h.stop();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    assert_peaks(&h, &[0.0, 0.0, 0.0, 0.1 * TEN_DB, 0.0, 0.0]);
    let snap = h.snapshot();
    assert_eq!(snap.bass.plays_on, ["LFE"]);
    let sub = snap.speaker_levels.iter().find(|l| l.speaker_id == "LFE");
    let sub = sub.unwrap().levels.peak_db;
    assert!((sub - -10.0).abs() < 0.2, "the meter shows {sub} dB");
    h.stop();
    h.set_bass(BassSettings {
        lfe_gain_db: 0.0,
        ..Default::default()
    })
    .unwrap();
    assert_peaks(&h, &[0.0, 0.0, 0.0, 0.1, 0.0, 0.0]);
}

fn bass_up(h: &AudioEngineHandle, volume_db: f32) {
    h.set_processing(crate::processing::ProcessingConfig {
        volume_db,
        tone: audio_ninja::tone::ToneSettings {
            bass_db: 12.0,
            ..Default::default()
        },
        ..h.snapshot().processing
    });
}

/// The bass control turns up what the speakers, the subwoofer and a stereo
/// zone play, and room correction stays on top of it.
#[test]
fn test_the_tone_is_on_every_output_and_leaves_the_correction() {
    use audio_ninja::sink::http_stream;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bass.wav");
    // At 20 Hz the control does all it can; the LFE comes 10 dB up.
    write_tones(&path, 20.0, [0.05, 0.0, 0.0, 0.01, 0.0, 0.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let hub = http_stream::StreamHub::new(h.clock());
    let _ = http_stream::install(hub);
    let zone = "http:tone-zone".to_string();
    http_stream::installed()
        .unwrap()
        .add_stream("tone-zone", 200)
        .unwrap();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    let mut routes = wires(&[("FL", 0), ("LFE", 1)]);
    routes[0].trim_db = -6.0;
    h.set_routing(routes.clone()).unwrap();
    h.set_zones(vec![zone.clone()]).unwrap();
    h.load(path).unwrap();
    let played = || {
        let tap: OutputTap = Default::default();
        h.set_tap(Some(tap.clone()));
        h.play().unwrap();
        assert!(wait_for(Duration::from_secs(3), || tapped(&tap, &zone)
            .first()
            .is_some_and(|c| c.len() > 16_384)));
        h.stop();
        h.set_tap(None);
        [("null:8", 0), ("null:8", 1), (zone.as_str(), 0)].map(|(sink, ch)| {
            let sound = &tapped(&tap, sink)[ch][8192..16_384];
            sound.iter().fold(0f32, |m, x| m.max(x.abs()))
        })
    };
    let flat = played();
    bass_up(&h, 0.0);
    let up = played();
    for (flat, up) in flat.into_iter().zip(up) {
        let db = 20.0 * (up / flat).log10();
        assert!((db - 12.0).abs() < 0.2, "{db} dB: {flat} to {up}");
    }
    assert_eq!(h.snapshot().routes, routes);
}

/// Turned up at a low volume, loud bass is heard in full; at full volume the
/// limiter keeps it below full level. Also when the volume jumps.
#[test]
fn test_a_boost_uses_the_room_that_the_volume_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bass.wav");
    write_tones(&path, 20.0, [0.6; 6]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_default_sink("null:6".into()).unwrap();
    h.load(path).unwrap();
    bass_up(&h, -20.0);
    let quiet = peaks(&h)[0];
    let all = 0.6 * 10f32.powf((12.0 - 20.0) / 20.0);
    assert!((quiet / all - 1.0).abs() < 0.03, "{quiet}, not {all}");

    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    for volume_db in [0.0, -20.0, 0.0, -3.0] {
        bass_up(&h, volume_db);
        std::thread::sleep(Duration::from_millis(60));
    }
    let data = tap.lock().unwrap();
    let loudest = data.sinks[0].1[0].iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(loudest > 0.5 && loudest < 0.72, "{loudest}");
}

/// A sink with two channels, a layout with or without a subwoofer: the LFE is
/// heard from the fronts.
#[test]
fn test_lfe_is_heard_without_a_subwoofer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lfe.wav");
    write_tones(&path, 40.0, [0.0, 0.0, 0.0, 0.1, 0.0, 0.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.load(path).unwrap();
    let half = 0.05 * TEN_DB;
    for layout in [SpeakerLayout::stereo(), SpeakerLayout::surround_5_1()] {
        h.apply_layout(&layout).unwrap();
        assert_peaks(&h, &[half, half]);
        assert_eq!(h.snapshot().bass.plays_on, ["FL", "FR"]);
        h.stop();
    }
    // Wired by hand, without the subwoofer.
    h.set_routing(wires(&[("FL", 4), ("FR", 5)])).unwrap();
    assert_peaks(&h, &[0.0, 0.0, 0.0, 0.0, half, half, 0.0, 0.0]);
    h.stop();
    // Small speakers are spared it.
    h.set_bass(small(&["FL", "FR"])).unwrap();
    assert_peaks(&h, &[0.0; 8]);
    assert!(h.snapshot().bass.plays_on.is_empty());
}

#[test]
fn test_bass_of_small_speakers_plays_on_the_wired_subwoofer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bass.wav");
    write_tones(&path, 20.0, [0.2, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    h.set_bass(small(&["FL"])).unwrap();
    let mut routes = wires(&[("FL", 0), ("FR", 1), ("LFE", 2)]);
    // The subwoofer's own level and delay are its route's.
    routes[2].trim_db = -6.0206;
    routes[2].delay_ms = 5.0;
    h.set_routing(routes).unwrap();
    h.load(path).unwrap();
    // 20 Hz is two octaves below the crossover: 48 dB less for a small one.
    let got = peaks(&h);
    assert!(got[0] < 0.002 && got[1] == 0.0, "{got:?}");
    assert!((got[2] - 0.1).abs() < 0.002, "{got:?}");
    assert_eq!(h.snapshot().bass.crossed_over, ["FL"]);
    h.stop();
    // Unplug it: the bass stays with the large front right.
    h.set_routing(wires(&[("FL", 0), ("FR", 1)])).unwrap();
    let got = peaks(&h);
    assert!(got[0] < 0.002 && (got[1] - 0.2).abs() < 0.004, "{got:?}");
}

/// The room's crossovers and LFE gain are not in a stereo zone, which has
/// speakers of its own.
#[test]
fn test_a_stereo_zone_keeps_the_whole_sound() {
    use audio_ninja::sink::http_stream;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bass.wav");
    write_tones(&path, 20.0, [0.2, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let hub = http_stream::StreamHub::new(h.clock());
    let _ = http_stream::install(hub);
    let zone = "http:bass-zone".to_string();
    http_stream::installed()
        .unwrap()
        .add_stream("bass-zone", 200)
        .unwrap();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    h.set_zones(vec![zone.clone()]).unwrap();
    h.set_bass(small(&["FL", "FR", "C", "SL", "SR"])).unwrap();
    h.load(path).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(3), || tapped(&tap, "null:6")
        .first()
        .is_some_and(|c| c.len() > 16_384)));
    h.stop();
    let peak = |sink: &str, ch: usize| {
        tapped(&tap, sink)[ch][8192..16_384]
            .iter()
            .fold(0f32, |m, x| m.max(x.abs()))
    };
    assert!(peak("null:6", 0) < 0.002);
    assert!((peak("null:6", 3) - 0.2).abs() < 0.004);
    assert!((peak(&zone, 0) - 0.2).abs() < 1e-3);
}

/// Every speaker is limited by itself, so the mix of many can add up to more
/// than full scale.
#[test]
fn test_a_stereo_zone_does_not_clip() {
    use audio_ninja::sink::http_stream;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loud.wav");
    write_tones(&path, 220.0, [1.0, 1.0, 1.0, 0.0, 1.0, 1.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let hub = http_stream::StreamHub::new(h.clock());
    let _ = http_stream::install(hub);
    let zone = "http:loud-zone".to_string();
    http_stream::installed()
        .unwrap()
        .add_stream("loud-zone", 200)
        .unwrap();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    h.set_zones(vec![zone.clone()]).unwrap();
    h.load(path).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(3), || tapped(&tap, &zone)
        .first()
        .is_some_and(|c| c.len() > 16_384)));
    h.stop();
    for (c, ch) in tapped(&tap, &zone).iter().enumerate() {
        let peak = ch.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!((0.8..1.0).contains(&peak), "channel {c}: {peak}");
    }
}

/// Headphones on the room's own output have no subwoofer.
#[test]
fn test_binaural_rendering_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bass.wav");
    write_tones(&path, 40.0, [0.2, 0.2, 0.0, 0.0, 0.0, 0.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&SpeakerLayout::from_preset("2.1").unwrap())
        .unwrap();
    h.set_default_sink("null:4".into()).unwrap();
    h.set_processing(crate::processing::ProcessingConfig {
        binaural: true,
        ..Default::default()
    });
    h.load(path).unwrap();
    let before = peaks(&h);
    h.stop();
    h.set_bass(small(&["FL", "FR"])).unwrap();
    assert_eq!(peaks(&h), before);
    assert!(before[0] > 0.1 && before[2] == 0.0, "{before:?}");
}

#[test]
fn test_the_test_tone_is_for_the_bare_speaker() {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    h.set_bass(small(&["FL"])).unwrap();
    h.test_tone(Some("LFE".into())).unwrap();
    assert!(wait_for(Duration::from_secs(2), || h
        .snapshot()
        .output_levels
        .get(3)
        .is_some_and(|l| (l.peak_db - -20.0).abs() < 0.1)));
    h.test_tone(None).unwrap();
}

#[test]
fn test_changing_the_crossover_while_playing_does_not_click() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bass.wav");
    write_tones(&path, 60.0, [0.3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&SpeakerLayout::surround_5_1()).unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    h.load(path).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(150));
    h.set_bass(small(&["FL"])).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    h.set_bass(BassSettings::default()).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    h.stop();
    let out = tapped(&tap, "null:6");
    let step = 0.3 * std::f32::consts::TAU * 60.0 / 48_000.0;
    for ch in [0, 3] {
        let got = largest_step(&out[ch]);
        assert!(got > 0.1 * step && got < 1.6 * step, "{ch}: {got}");
    }
}

// ===== Another seat =====

fn to_the_left() -> Seat {
    Seat {
        right_m: -1.0,
        front_m: 0.0,
    }
}

/// 5.1 with the speakers at real distances.
fn living_room() -> SpeakerLayout {
    let mut layout = SpeakerLayout::surround_5_1();
    for (i, s) in layout.speakers.iter_mut().enumerate() {
        s.distance = 2.2 + 0.1 * i as f32;
    }
    layout
}

/// When the first sound of each channel comes, and how loud it gets.
fn onsets(channels: &[Vec<f32>]) -> Vec<(usize, f32)> {
    channels
        .iter()
        .map(|c| {
            let first = c.iter().position(|x| x.abs() > 1e-6).unwrap_or(usize::MAX);
            (first, *c.last().unwrap())
        })
        .collect()
}

/// The seat comes on top of what each speaker's wiring, and so a calibration,
/// gives it.
#[test]
fn test_a_seat_adds_to_the_calibrated_delays_and_levels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dc.wav");
    write_signal(&path, 2, 48_000, |_| LEVEL);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&living_room()).unwrap();
    let mut routes = wires(&[("FL", 0), ("FR", 1)]);
    (routes[0].delay_ms, routes[0].trim_db) = (2.0, -3.0);
    (routes[1].delay_ms, routes[1].trim_db) = (0.5, 0.0);
    h.set_routing(routes.clone()).unwrap();
    h.load(path).unwrap();
    let main = onsets(&first_samples(&h, 9_600)[..2]);
    h.stop();

    h.set_seat(to_the_left()).unwrap();
    let changes = h.snapshot().seat.changes;
    let ids: Vec<&str> = changes.iter().map(|c| c.speaker_id.as_str()).collect();
    assert_eq!(ids, ["FL", "FR"], "only the speakers that play count");
    assert!(changes[0].delay_ms > 2.0 && changes[1].delay_ms == 0.0);
    let there = onsets(&first_samples(&h, 9_600)[..2]);
    for ((m, t), c) in main.iter().zip(&there).zip(&changes) {
        let later = (t.0 - m.0) as f32 / 48.0;
        assert!((later - c.delay_ms).abs() < 0.03, "{later} ms, {c:?}");
        let level = 20.0 * (t.1 / m.1).log10();
        assert!((level - c.gain_db).abs() < 0.05, "{level} dB, {c:?}");
    }
    assert_eq!(h.snapshot().routes, routes, "the wiring stays as it is");

    h.stop();
    h.set_seat(Seat::MAIN).unwrap();
    assert!(h.snapshot().seat.changes.is_empty());
    assert_eq!(onsets(&first_samples(&h, 9_600)[..2]), main);
}

#[test]
fn test_changing_the_seat_while_playing_does_not_click() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_sine(&path, 2, 3.0, 0.3);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&living_room()).unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    h.load(path).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    let seat = |right_m, front_m| Seat { right_m, front_m };
    for (wait, to) in [
        (150, to_the_left()),
        (150, seat(1.2, -0.6)),
        (10, seat(0.0, -1.5)),
        (150, Seat::MAIN),
    ] {
        std::thread::sleep(Duration::from_millis(wait));
        h.set_seat(to).unwrap();
    }
    // A speaker that is moved while somebody sits elsewhere.
    h.set_seat(to_the_left()).unwrap();
    let mut moved = living_room();
    moved.speakers[0].distance += 0.7;
    h.switch_layout(&moved, Vec::new()).unwrap();
    assert!((h.snapshot().seat.changes[0].distance_m - 2.55).abs() < 0.01);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(h.snapshot().state, PlayState::Playing);
    h.stop();
    let step = 0.3 * std::f32::consts::TAU * 1000.0 / 48_000.0;
    // Past the start, which the file begins with a sine from zero.
    for (i, ch) in tapped(&tap, "null:6")[..2].iter().enumerate() {
        let got = largest_step(ch);
        assert!(got > 0.5 * step && got < 1.02 * step, "{i}: {got}, {step}");
        // Nor a hole: every 5 ms have sound in them.
        let quiet = ch[960..ch.len() - 960]
            .chunks(240)
            .position(|c| c.iter().all(|x| x.abs() < 0.02));
        assert_eq!(quiet, None, "channel {i}");
    }
    assert_eq!(h.snapshot().underruns, 0);
}

/// Other rooms, headphones and a tone for the bare speaker don't move with
/// whoever sits down in this one.
#[test]
fn test_a_seat_is_for_the_rooms_speakers_only() {
    use audio_ninja::sink::http_stream;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dc.wav");
    write_signal(&path, 2, 48_000, |_| LEVEL);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let hub = http_stream::StreamHub::new(h.clock());
    let _ = http_stream::install(hub);
    let zone = "http:seat-zone".to_string();
    let streams = http_stream::installed().unwrap();
    streams.add_stream("seat-zone", 200).unwrap();
    h.apply_layout(&living_room()).unwrap();
    h.set_default_sink("null:6".into()).unwrap();
    h.set_zones(vec![zone.clone()]).unwrap();
    h.load(path.clone()).unwrap();
    let play = || {
        let tap: OutputTap = Default::default();
        h.set_tap(Some(tap.clone()));
        h.play().unwrap();
        let long = |sink: &str| tapped(&tap, sink).first().map_or(0, Vec::len) > 9_600;
        assert!(wait_for(Duration::from_secs(3), || long("null:6") && long(&zone)));
        h.stop();
        h.set_tap(None);
        let cut = |sink: &str| -> Vec<Vec<f32>> {
            tapped(&tap, sink)
                .iter()
                .map(|c| c[..9_600].to_vec())
                .collect()
        };
        (cut("null:6"), cut(&zone))
    };
    let (room, elsewhere) = play();
    h.set_seat(to_the_left()).unwrap();
    let (moved, same) = play();
    assert!(room != moved);
    let largest = |a: &[Vec<f32>], b: &[Vec<f32>]| {
        let pairs = a.iter().flatten().zip(b.iter().flatten());
        pairs.map(|(a, b)| (a - b).abs()).fold(0f32, f32::max)
    };
    assert_eq!(largest(&elsewhere, &same), 0.0, "the zone");

    // Headphones on the room's own output.
    h.set_zones(Vec::new()).unwrap();
    h.set_processing(crate::processing::ProcessingConfig {
        binaural: true,
        ..Default::default()
    });
    h.load(path.clone()).unwrap();
    let there = first_samples(&h, 9_600);
    h.set_seat(Seat::MAIN).unwrap();
    h.load(path).unwrap();
    assert_eq!(largest(&first_samples(&h, 9_600), &there), 0.0);
    h.stop();
}

#[path = "../../../iamf/tests/common/iamf_writer.rs"]
pub(super) mod iamf_writer;

/// The level of a `iamf_writer::sine` in one channel, 1 = as written.
fn level_of(x: &[f32]) -> f32 {
    let rms = (x.iter().map(|x| x * x).sum::<f32>() / x.len() as f32).sqrt();
    rms / (0.25 / 2f32.sqrt())
}

/// An IAMF object is rendered for the layout, follows a layout switch
/// without losing its place, and goes to the ears when headphones are on.
#[test]
fn test_iamf_object_follows_the_layout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("object.iamf");
    // Two seconds of an object at the left side.
    std::fs::write(&path, iamf_writer::object(90, 0, 96_000)).unwrap();
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let wire = |layout: &SpeakerLayout| -> Vec<Route> {
        let ids = layout.ids();
        let routes = ids.iter().enumerate();
        routes.map(|(i, id)| route(id, "null:8", i)).collect()
    };
    let seven = SpeakerLayout::surround_7_1();
    h.switch_layout(&seven, wire(&seven)).unwrap();
    let info = h.load(path).unwrap();
    assert_eq!(info.iamf.as_ref().unwrap().layout, "7.1");
    assert_eq!(info.channels, 8);

    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    // The writer's sine is 500 Hz: whole periods in 9600 frames.
    let levels = |out: &[Vec<f32>], from: usize| -> Vec<f32> {
        out.iter()
            .map(|c| level_of(&c[from..from + 4_800]))
            .collect()
    };
    let side = seven.ids().iter().position(|id| id == "SL").unwrap();
    let got = levels(&tapped(&tap, "null:8"), 0);
    for (i, l) in got.iter().enumerate() {
        let want = if i == side { 1.0 } else { 0.0 };
        assert!((l - want).abs() < 0.02, "7.1: {got:?}");
    }

    // In 5.1 the side is between the front and the surround.
    let five = SpeakerLayout::surround_5_1();
    h.switch_layout(&five, wire(&five)).unwrap();
    let snap = h.snapshot();
    assert_eq!(snap.media.unwrap().iamf.unwrap().layout, "5.1");
    std::thread::sleep(Duration::from_millis(300));
    let out = tapped(&tap, "null:8");
    let got = levels(&out, out[0].len() - 4_800);
    assert!((got[0] - 0.37).abs() < 0.03 && (got[4] - 0.93).abs() < 0.03);
    assert!(got[1] < 0.01 && got[5] < 0.01, "5.1: {got:?}");
    // The sine carried on where it was: one switch, no gap but the mute.
    assert!(out.iter().all(|c| largest_step(c) < 0.03));

    // Headphones: the left ear, on the front pair.
    h.set_processing(crate::processing::ProcessingConfig {
        binaural: true,
        ..h.snapshot().processing
    });
    std::thread::sleep(Duration::from_millis(300));
    let out = tapped(&tap, "null:8");
    let got = levels(&out, out[0].len() - 4_800);
    assert!(got[0] > 1.1 * got[1] && got[1] > 0.0, "ears: {got:?}");
    assert!(got[2..].iter().all(|l| *l < 1e-3), "ears: {got:?}");
    h.stop();
}

/// The file's loudness is known, so the gain is right from the first block.
#[test]
fn test_iamf_loudness_metadata_sets_the_gain_at_once() {
    use crate::processing::{LoudnessSetting, ProcessingConfig};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("object.iamf");
    // Says −20 LKFS.
    std::fs::write(&path, iamf_writer::object(30, 0, 48_000)).unwrap();
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.set_processing(ProcessingConfig {
        loudness: Some(LoudnessSetting::Custom { lufs: -26.0 }),
        ..Default::default()
    });
    h.load(path).unwrap();
    let out = first_samples(&h, 9_600);
    let first = level_of(&out[0][..960]);
    let later = level_of(&out[0][8_640..9_600]);
    assert!((first - 0.501).abs() < 0.01, "first block: {first}");
    assert!((later - first).abs() < 0.001, "{first} then {later}");
}

// ===== Bluetooth outputs =====

use audio_ninja::sink::{set_output_settings, OutputSettings};

fn use_output(id: &str, use_as: OutputUse, latency_ms: Option<u32>) {
    let chosen = OutputSettings {
        bluetooth: Some(true),
        use_as: Some(use_as),
        latency_ms,
    };
    set_output_settings(id, chosen).unwrap();
}

/// An engine with a stereo layout, `FL` and `FR` wired to the given sinks.
fn wired(left: &str, right: &str) -> (AudioEngine, AudioEngineHandle) {
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&layout_of(&["FL", "FR"])).unwrap();
    h.set_routing(vec![route("FL", left, 0), route("FR", right, 0)])
        .unwrap();
    (engine, h)
}

/// Frames a sink has played in this run, from what the engine shows.
fn sink<'a>(snap: &'a EngineSnapshot, id: &str) -> &'a SinkStatus {
    let found = snap.sinks.iter().find(|s| s.id == id);
    found.unwrap_or_else(|| panic!("{id} is not open"))
}

/// The card's case: a Bluetooth output as one speaker makes the others wait.
#[test]
fn test_the_room_waits_for_a_bluetooth_speaker() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("a.wav");
    write_sine(&wav, 2, 4.0, 0.5);
    use_output("null:51", OutputUse::OneSpeaker, None);
    let (_engine, h) = wired("null:51", "null:4");
    h.load(wav).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(900));

    let snap = h.snapshot();
    assert!(snap.sinks[0].id == "null:4", "a wired output is the master");
    assert_eq!(snap.added_delay_ms, 200.0);
    let (bt, wired) = (sink(&snap, "null:51"), sink(&snap, "null:4"));
    assert_eq!((bt.channels, bt.device_latency_ms), (1, 200.0));
    // The wired output has 200 ms more in its queue: that much later it plays.
    let ahead = (wired.queued_frames as f64 - bt.queued_frames as f64) / 48.0;
    assert!((ahead - 200.0).abs() < 60.0, "{ahead} ms");
    let stage = |s: &SinkStatus, n: &str| s.latency.iter().find(|l| l.name == n).map(|l| l.ms);
    assert_eq!(stage(wired, "wait"), Some(200.0));
    assert_eq!(stage(bt, "wait"), None);
    assert!(wired.total_latency_ms > 250.0, "{wired:?}");
    let spread = (wired.total_latency_ms - bt.total_latency_ms).abs();
    assert!(spread < 60.0, "both budgets are the same: {spread} ms");
    // Both are heard when the timeline says.
    for s in [bt, wired] {
        let err = s.timeline_error_ms.expect("running");
        assert!(err.abs() < 25.0, "{} is {err} ms off", s.id);
        assert_eq!((s.overruns, s.behind_ms), (0, 0.0), "{}", s.id);
    }

    // They line up again after a pause and a seek.
    h.pause();
    assert!(wait_for(Duration::from_secs(2), || h.snapshot().state
        == PlayState::Paused));
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    h.seek(96_000);
    std::thread::sleep(Duration::from_millis(500));
    let snap = h.snapshot();
    let lead =
        sink(&snap, "null:4").queued_frames as f64 - sink(&snap, "null:51").queued_frames as f64;
    assert!(
        (lead / 48.0 - 200.0).abs() < 60.0,
        "after a seek: {lead} frames"
    );
}

#[test]
fn test_the_end_is_played_on_the_outputs_that_waited() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("a.wav");
    write_sine(&wav, 2, 0.6, 0.5);
    use_output("null:52", OutputUse::OneSpeaker, Some(300));
    let (_engine, h) = wired("null:4", "null:52");
    h.load(wav).unwrap();
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(4), || h.snapshot().state
        == PlayState::Stopped));
    let snap = h.snapshot();
    assert_eq!(snap.position, 28_800);
    assert!(snap.sinks.iter().all(|s| s.queued_frames == 0));
}

/// A Bluetooth zone gets the whole layout and is late on its own: the room
/// does not wait for it.
#[test]
fn test_a_bluetooth_zone_plays_everything_a_little_behind() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("a.wav");
    // FL, FR, C, LFE, RL and RR each at a level of its own.
    write_levels(&wav, 6, |c| [0.1, 0.05, 0.02, 0.9, 0.2, 0.04][c]);
    let chosen = OutputSettings {
        bluetooth: Some(true),
        ..Default::default()
    };
    set_output_settings("null:53", chosen).unwrap();
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    let layout = SpeakerLayout::from_preset("5.1").unwrap();
    h.apply_layout(&layout).unwrap();
    let all = layout.ids().into_iter().enumerate();
    h.set_routing(all.map(|(i, s)| route(&s, "null:8", i)).collect())
        .unwrap();
    h.set_zones(ids(&["null:53"])).unwrap();
    h.load(wav).unwrap();
    let tap: OutputTap = Default::default();
    h.set_tap(Some(tap.clone()));
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(500));

    let snap = h.snapshot();
    assert_eq!(snap.added_delay_ms, 0.0, "the room does not wait");
    let zone = sink(&snap, "null:53");
    assert_eq!((zone.channels, zone.behind_ms), (2, 200.0));
    let err = zone.timeline_error_ms.expect("running");
    assert!(err.abs() < 25.0, "{err} ms");
    h.set_tap(None);
    let side = std::f32::consts::FRAC_1_SQRT_2;
    let left = 0.1 + side * (0.02 + 0.2);
    let right = 0.05 + side * (0.02 + 0.04);
    let got = tapped(&tap, "null:53");
    assert!(
        (got[0][4000] - left).abs() < 1e-3,
        "{} not {left}",
        got[0][4000]
    );
    assert!(
        (got[1][4000] - right).abs() < 1e-3,
        "{} not {right}",
        got[1][4000]
    );
}

#[test]
fn test_a_bluetooth_output_is_wired_only_as_one_speaker() {
    use_output("null:54", OutputUse::StereoZone, None);
    let engine = AudioEngine::spawn(OutputKind::Null);
    let h = engine.handle();
    h.apply_layout(&layout_of(&["FL", "FR"])).unwrap();
    let err = h.set_routing(vec![route("FL", "null:54", 0)]).unwrap_err();
    assert!(err.to_string().contains("as one speaker"), "{err}");

    use_output("null:54", OutputUse::OneSpeaker, None);
    assert!(h.set_zones(ids(&["null:54"])).is_err());
    let both = vec![route("FL", "null:54", 0), route("FR", "null:54", 0)];
    let err = h.set_routing(both).unwrap_err();
    assert!(err.to_string().contains("both FL and FR"), "{err}");
    h.set_routing(vec![route("FL", "null:54", 0)]).unwrap();
}

/// A live input cannot be read ahead: what waits comes in while it plays.
#[test]
fn test_a_live_input_waits_for_a_bluetooth_speaker_too() {
    use audio_ninja::live;
    use std::sync::mpsc;

    let (mut writer, input) = live::channel("test input", 48_000, 2, 30);
    let (stop, stopped) = mpsc::channel::<()>();
    let feeding = std::thread::spawn(move || {
        let start = Instant::now();
        let mut sent = 0;
        while stopped.recv_timeout(Duration::from_millis(5)) == Err(mpsc::RecvTimeoutError::Timeout)
        {
            let due = (start.elapsed().as_secs_f64() * 48_000.0) as usize;
            writer.push(&vec![0.25f32; (due - sent) * 2], 2, |x| x);
            sent = due;
        }
    });
    use_output("null:59", OutputUse::OneSpeaker, None);
    let (_engine, h) = wired("null:4", "null:59");
    h.load_live(input).unwrap();
    h.play().unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let snap = h.snapshot();
    assert_eq!(snap.added_delay_ms, 200.0);
    for s in &snap.sinks {
        let err = s.timeline_error_ms.expect("running");
        assert!(err.abs() < 25.0, "{} is {err} ms off", s.id);
        assert_eq!(s.underruns, 0, "{} never ran dry", s.id);
    }
    drop(stop);
    feeding.join().unwrap();
}

/// Changing the latency of an open output takes effect at once.
#[test]
fn test_reopening_a_sink_keeps_the_position() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("a.wav");
    write_sine(&wav, 2, 4.0, 0.5);
    use_output("null:55", OutputUse::OneSpeaker, None);
    let (_engine, h) = wired("null:4", "null:55");
    h.load(wav).unwrap();
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(3), || h.snapshot().position > 24_000));
    use_output("null:55", OutputUse::OneSpeaker, Some(120));
    let before = h.snapshot().position;
    h.reopen_sink("null:55".into()).unwrap();
    h.reopen_sink("null:9".into()).unwrap(); // not open: nothing to do
    std::thread::sleep(Duration::from_millis(400));
    let snap = h.snapshot();
    assert_eq!(snap.state, PlayState::Playing);
    assert_eq!(snap.added_delay_ms, 120.0);
    assert!(snap.position > before && snap.position < before + 48_000);
}

#[test]
fn test_start_plan() {
    let info = |id: &str, latency_ms, use_as| {
        use_output(id, use_as, latency_ms);
        audio_ninja::sink::probe_sink(id).unwrap()
    };
    let ms = |n: i64| n * 1_000_000;
    let plain = audio_ninja::sink::probe_sink("null").unwrap();
    let slow = info("null:56", None, OutputUse::OneSpeaker);
    let slower = info("null:57", Some(300), OutputUse::OneSpeaker);
    let zone = info("null:58", None, OutputUse::StereoZone);

    // Wired only: the master's latency, and nobody waits.
    let p = StartPlan::new(&[(&plain, 20_000_000, false), (&plain, 0, false)], 2);
    assert_eq!((p.budget_ns, p.waits), (ms(20), false));
    assert!(p.sinks.iter().all(|s| *s == Default::default()));

    // Two Bluetooth speakers: everything waits for the slower one, but for
    // the network sink, which is sent its audio with the time to play it.
    let sinks = [
        (&plain, 20_000_000, false),
        (&slow, 10_000_000, false),
        (&slower, 0, false),
        (&plain, 5_000_000, true),
    ];
    let p = StartPlan::new(&sinks, 4);
    assert_eq!((p.budget_ns, p.waits), (ms(300), true));
    let holds: Vec<i64> = p.sinks.iter().map(|s| s.hold_ns).collect();
    assert_eq!(holds, [ms(280), ms(100), 0, 0]);
    assert_eq!(p.sinks[1].unreported_ns, ms(190));

    // A zone is late by what it is slower than the room.
    let p = StartPlan::new(&[(&plain, 20_000_000, false), (&zone, 0, false)], 1);
    assert_eq!((p.budget_ns, p.waits), (ms(20), false));
    assert_eq!(p.sinks[1].behind_ns, ms(180));
    // On its own it has nothing to be behind.
    let p = StartPlan::new(&[(&zone, 0, false)], 0);
    assert_eq!((p.budget_ns, p.sinks[0].behind_ns), (ms(200), 0));
}
