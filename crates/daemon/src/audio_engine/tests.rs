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

fn wait_for(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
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
        timeline: Some(MediaTimeline::new(0, 48_000)),
        emitted: 0,
        run_start: Vec::new(),
        aligned: Vec::new(),
        drift_ms: Vec::new(),
        slipped: Vec::new(),
        next_drift_ns: 0,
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
}

#[test]
fn test_live_input_plays_through_the_engine() {
    use audio_ninja::live;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    // A fake capture: a 440 Hz stereo tone pushed in real time.
    let (mut writer, input) = live::channel("test input", 48_000, 2, 30);
    let alive = Arc::new(AtomicBool::new(true));
    let feeding = {
        let alive = alive.clone();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut sent = 0usize;
            while alive.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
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
    let snap = h.snapshot();
    assert!(snap.position > p1 + 9_600, "{} → {}", p1, snap.position);
    assert_eq!(snap.state, PlayState::Playing);
    let live = snap.live.unwrap();
    assert!(live.stats.backlog_ms < 100.0, "{live:?}");
    assert_eq!(live.stats.underflows, 0, "{live:?}");
    assert_eq!(snap.underruns, 0, "the outputs never ran dry");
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
    h.play().unwrap();
    assert!(wait_for(Duration::from_secs(2), || h
        .snapshot()
        .live
        .is_some_and(
            |l| l.stats.backlog_ms < 100.0 && l.stats.overruns == 0
        )));

    alive.store(false, Ordering::Release);
    feeding.join().unwrap();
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
