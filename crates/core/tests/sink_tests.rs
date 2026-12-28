// SPDX-License-Identifier: Apache-2.0

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use audio_ninja::sink::{list_sinks, open_sink, probe_sink, SinkError, SinkKind};

#[test]
fn test_null_sink_paces_in_real_time() {
    let mut sink = open_sink("null", 48_000).unwrap();
    let queued = vec![0.1f32; 24_000 * 2]; // 500 ms
    assert_eq!(sink.write_interleaved(&queued), 24_000);
    let started = Instant::now();
    sink.shared().running.store(true, Ordering::Release);
    std::thread::sleep(Duration::from_millis(300));
    let played = sink.shared().frames_played.load(Ordering::Relaxed);
    // A busy computer sleeps longer than it was told to.
    let elapsed = started.elapsed();
    let expect = ((elapsed.as_secs_f64() * 48_000.0) as u64).min(24_000);
    assert!(
        played.abs_diff(expect) <= 4_800,
        "played {played} frames in {elapsed:?}"
    );
}

#[test]
fn test_null_sink_counts_underruns() {
    let sink = open_sink("null", 48_000).unwrap();
    sink.shared().running.store(true, Ordering::Release);
    std::thread::sleep(Duration::from_millis(50));
    assert!(sink.shared().underruns.load(Ordering::Relaxed) > 0);
}

#[test]
fn test_halted_sink_consumes_nothing() {
    let mut sink = open_sink("null", 48_000).unwrap();
    sink.write_interleaved(&vec![0.1f32; 4_800]);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(sink.shared().frames_played.load(Ordering::Relaxed), 0);
    assert_eq!(sink.shared().underruns.load(Ordering::Relaxed), 0);
}

#[test]
fn test_flush_empties_ring() {
    let mut sink = open_sink("null:8", 48_000).unwrap();
    sink.write_interleaved(&vec![0.1f32; 4_800 * 8]);
    assert_eq!(sink.queued_frames(), 4_800);
    assert!(sink.shared().flush_and_wait(Duration::from_millis(500)));
    assert_eq!(sink.queued_frames(), 0);
}

#[test]
fn test_null_sink_channel_counts() {
    assert_eq!(open_sink("null", 48_000).unwrap().channels(), 2);
    let eight = open_sink("null:8", 48_000).unwrap();
    assert_eq!(eight.channels(), 8);
    assert_eq!(eight.id(), "null:8");
    assert_eq!(eight.info().kind, SinkKind::Null);
    assert!(eight.info().capabilities.discrete_channels);
}

#[test]
fn test_unknown_sinks_are_not_found() {
    for id in ["", "nope", "null:0", "null:99", "cpal:no such device"] {
        assert!(
            matches!(open_sink(id, 48_000).err(), Some(SinkError::NotFound(_))),
            "{id}"
        );
        assert!(
            matches!(probe_sink(id), Err(SinkError::NotFound(_))),
            "{id}"
        );
    }
}

#[test]
fn test_list_includes_null_sinks() {
    let sinks = list_sinks();
    assert!(sinks.iter().any(|s| s.id == "null" && s.channels == 2));
    assert!(sinks.iter().any(|s| s.id == "null:8" && s.channels == 8));
    // Ids are unique, so routes can name sinks unambiguously.
    let mut ids: Vec<_> = sinks.iter().map(|s| s.id.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), sinks.len());
}

#[test]
fn test_probe_matches_open() {
    let probed = probe_sink("null:6").unwrap();
    let opened = open_sink("null:6", 48_000).unwrap();
    assert_eq!(&probed, opened.info());
}
