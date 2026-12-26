// SPDX-License-Identifier: Apache-2.0

//! Network speakers: the playout logic against a recording sink, and the
//! daemon side and reference speaker end to end over UDP on localhost.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use audio_ninja::clock::{Clock, ManualClock, SkewedClock};
use audio_ninja::sink::rtp::{RtpServer, LEAD_NS};
use audio_ninja::sink::{SinkCapabilities, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use audio_ninja::speaker::{OriginClock, Playout, Speaker, SpeakerConfig};
use audio_ninja::speaker_proto::{self as proto, MediaPacket, Payload};

const MS: i64 = 1_000_000;
const RATE: u32 = 48_000;

/// Records what is written; the test plays the consumer by hand.
struct Recorder {
    info: SinkInfo,
    shared: Arc<SinkShared>,
    data: Recorded,
}

type Recorded = Arc<Mutex<Vec<f32>>>;

fn recorder(channels: usize) -> (Box<dyn SpeakerSink>, Arc<SinkShared>, Recorded) {
    let shared = Arc::new(SinkShared::default());
    let data = Arc::new(Mutex::new(Vec::new()));
    let sink = Recorder {
        info: SinkInfo {
            id: "rec".into(),
            name: "Recorder".into(),
            kind: SinkKind::Null,
            channels,
            capabilities: SinkCapabilities {
                discrete_channels: true,
                max_channels: channels,
                sample_rates: vec![RATE],
                stereo_zone: false,
            },
            clock_domain: "test".into(),
            is_default: false,
            codec: None,
            local: None,
        },
        shared: shared.clone(),
        data: data.clone(),
    };
    (Box::new(sink), shared, data)
}

impl SpeakerSink for Recorder {
    fn info(&self) -> &SinkInfo {
        &self.info
    }
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn shared(&self) -> &Arc<SinkShared> {
        &self.shared
    }
    fn queued_frames(&self) -> usize {
        0
    }
    fn free_frames(&self) -> usize {
        RATE as usize
    }
    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        self.data.lock().unwrap().extend_from_slice(samples);
        samples.len() / self.info.channels // whole frames, as every sink
    }
}

/// A packet of `frames` frames, all `value`, starting at stream frame `ts`
/// and due at `pts`.
fn packet(ts: u32, frames: usize, value: f32, pts: i64, epoch: u16) -> MediaPacket {
    MediaPacket {
        sequence: (ts / frames as u32) as u16,
        timestamp: ts,
        ssrc: 1,
        marker: false,
        pts_ns: pts,
        sample_rate: RATE,
        epoch,
        payload: Payload::Pcm(vec![proto::to_l16(value); frames]),
    }
}

fn frames_ns(frames: i64) -> i64 {
    frames * 1_000_000_000 / RATE as i64
}

/// Daemon time equals local time in the playout tests.
fn same(t: i64) -> Option<i64> {
    Some(t)
}

#[test]
fn test_playout_writes_in_order_and_starts_when_due() {
    let clock = Arc::new(ManualClock::new(0));
    let (sink, shared, data) = recorder(2);
    let mut p = Playout::new(sink, clock.clone());

    // Second packet arrives first; both are due 100 ms from now.
    p.push(packet(480, 480, 0.5, 100 * MS + frames_ns(480), 0));
    p.push(packet(0, 480, 0.25, 100 * MS, 0));
    p.tick(&same);
    {
        let d = data.lock().unwrap();
        assert_eq!(d.len(), 960 * 2, "both packets, both channels");
        assert!((d[0] - 0.25).abs() < 1e-3 && (d[1] - 0.25).abs() < 1e-3);
        assert!((d[960 * 2 - 1] - 0.5).abs() < 1e-3);
    }
    assert!(!shared.running.load(Ordering::Acquire), "not due yet");

    clock.set(100 * MS);
    p.tick(&same);
    assert!(shared.running.load(Ordering::Acquire), "started when due");
    assert!(p.stats().playing);

    // A packet that is already behind what was written is late.
    p.push(packet(0, 480, 0.9, 100 * MS, 0));
    assert_eq!(p.stats().late_packets, 1);
    assert_eq!(p.stats().packets, 3);
}

#[test]
fn test_playout_fills_a_lost_packet_only_when_due() {
    let clock = Arc::new(ManualClock::new(0));
    let (sink, shared, data) = recorder(1);
    let mut p = Playout::new(sink, clock.clone());

    p.push(packet(0, 480, 0.25, 50 * MS, 0));
    p.push(packet(960, 480, 0.5, 50 * MS + frames_ns(960), 0)); // 480..960 lost
    p.tick(&same);
    assert_eq!(
        data.lock().unwrap().len(),
        480,
        "waits for the missing packet"
    );

    // Frame 480 is due at 60 ms; the gap is filled 20 ms before.
    clock.set(39 * MS);
    p.tick(&same);
    assert_eq!(data.lock().unwrap().len(), 480);
    clock.set(41 * MS);
    p.tick(&same);
    let d = data.lock().unwrap().clone();
    assert_eq!(d.len(), 1440);
    assert!(
        d[480..960].iter().all(|&x| x == 0.0),
        "silence for the lost packet"
    );
    assert!((d[960] - 0.5).abs() < 1e-3);
    assert_eq!(p.stats().lost_frames, 480);

    // The missing packet turns up after all: too late.
    p.push(packet(480, 480, 0.9, 50 * MS + frames_ns(480), 0));
    assert_eq!(p.stats().late_packets, 1);
    let _ = shared;
}

#[test]
fn test_playout_drops_packets_too_late_to_start_with() {
    let clock = Arc::new(ManualClock::new(500 * MS));
    let (sink, _shared, data) = recorder(1);
    let mut p = Playout::new(sink, clock.clone());
    p.push(packet(0, 480, 0.1, 100 * MS, 0)); // long gone
    p.push(packet(480, 480, 0.2, 600 * MS, 0));
    p.tick(&same);
    let d = data.lock().unwrap();
    assert_eq!(d.len(), 480);
    assert!((d[0] - 0.2).abs() < 1e-3);
    assert_eq!(p.stats().late_packets, 1);
}

#[test]
fn test_playout_waits_for_the_clock() {
    let clock = Arc::new(ManualClock::new(0));
    let (sink, _shared, data) = recorder(1);
    let mut p = Playout::new(sink, clock.clone());
    p.push(packet(0, 480, 0.1, 100 * MS, 0));
    p.tick(&|_| None);
    assert!(
        data.lock().unwrap().is_empty(),
        "nothing written before clock sync"
    );
    p.tick(&same);
    assert_eq!(data.lock().unwrap().len(), 480);
}

#[test]
fn test_playout_new_epoch_drops_the_old_stream() {
    let clock = Arc::new(ManualClock::new(0));
    let (sink, shared, data) = recorder(1);
    let mut p = Playout::new(sink, clock.clone());
    p.push(packet(0, 480, 0.1, 10 * MS, 0));
    p.tick(&same);
    clock.set(10 * MS);
    p.tick(&same);
    assert!(shared.running.load(Ordering::Acquire));

    // Seek: new epoch, timestamps carry on from elsewhere.
    p.push(packet(1_000_000, 480, 0.7, 200 * MS, 1));
    assert!(!shared.running.load(Ordering::Acquire), "stopped");
    assert!(shared.flush.load(Ordering::Acquire), "queued audio dropped");
    p.tick(&same);
    assert_eq!(data.lock().unwrap().len(), 480, "waits for the flush");

    // The consumer flushes.
    shared.flush.store(false, Ordering::Release);
    p.tick(&same);
    let d = data.lock().unwrap().clone();
    assert_eq!(d.len(), 960);
    assert!((d[480] - 0.7).abs() < 1e-3);
    clock.set(200 * MS);
    p.tick(&same);
    assert!(
        shared.running.load(Ordering::Acquire),
        "new run starts when due"
    );
}

#[test]
fn test_playout_follows_timestamp_wrap() {
    let clock = Arc::new(ManualClock::new(0));
    let (sink, _shared, data) = recorder(1);
    let mut p = Playout::new(sink, clock.clone());
    let start = u32::MAX - 239; // wraps inside the first packet's successor
    p.push(packet(start, 480, 0.1, 100 * MS, 0));
    p.push(packet(
        start.wrapping_add(480),
        480,
        0.2,
        100 * MS + frames_ns(480),
        0,
    ));
    p.tick(&same);
    assert_eq!(data.lock().unwrap().len(), 960);
    assert_eq!(p.stats().lost_frames, 0);
}

#[test]
fn test_playout_corrects_a_late_start() {
    let clock = Arc::new(ManualClock::new(0));
    let (sink, shared, _data) = recorder(1);
    let mut p = Playout::new(sink, clock.clone());
    p.push(packet(0, 480, 0.1, 10 * MS, 0));
    p.push(packet(480, 480, 0.1, 10 * MS + frames_ns(480), 0));
    p.tick(&same);
    clock.set(10 * MS);
    p.tick(&same);
    assert!(shared.running.load(Ordering::Acquire));

    // The device reports frame 0 heard at 15 ms: 5 ms late.
    shared.heard_frame.store(0, Ordering::Relaxed);
    shared.heard_at_ns.store(15 * MS, Ordering::Release);
    clock.set(50 * MS);
    p.tick(&same);
    assert_eq!(
        shared.align_frames.load(Ordering::Acquire),
        240,
        "skip 5 ms"
    );
    let s = p.stats();
    assert_eq!(s.corrections, 1);
    assert!((s.sync_error_ms.unwrap() - 5.0).abs() < 1e-6);
}

/// A run started; the device reports frame 0 heard `err_ns` after it was due.
fn slip_after(err_ns: i64) -> (Playout, Arc<SinkShared>, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(0));
    let (sink, shared, _data) = recorder(1);
    let mut p = Playout::new(sink, clock.clone());
    p.push(packet(0, 480, 0.1, 10 * MS, 0));
    p.push(packet(480, 480, 0.1, 10 * MS + frames_ns(480), 0));
    p.tick(&same);
    clock.set(10 * MS);
    p.tick(&same);
    shared.heard_frame.store(0, Ordering::Relaxed);
    shared
        .heard_at_ns
        .store(10 * MS + err_ns, Ordering::Release);
    clock.set(50 * MS);
    p.tick(&same);
    (p, shared, clock)
}

#[test]
fn test_playout_slips_small_errors_a_frame_at_a_time() {
    // 0.4 ms late: under the 1 ms jump threshold, so a few frames are
    // skipped one at a time instead.
    let (p, shared, _) = slip_after(400_000);
    let slip = shared.align_frames.load(Ordering::Acquire);
    assert!((1..=4).contains(&slip), "slip {slip}");
    let s = p.stats();
    assert_eq!(s.corrections, 0);
    assert_eq!(s.slipped_frames, slip);

    // 0.4 ms early: frames are held back (repeated) instead.
    let (p, shared, _) = slip_after(-400_000);
    let slip = shared.align_frames.load(Ordering::Acquire);
    assert!((-4..=-1).contains(&slip), "slip {slip}");
    assert_eq!(p.stats().corrections, 0);

    // Within 0.2 ms nothing is done.
    let (p, shared, _) = slip_after(100_000);
    assert_eq!(shared.align_frames.load(Ordering::Acquire), 0);
    assert_eq!(p.stats().slipped_frames, 0);
}

/// The daemon's clock: 3.7 s ahead of this machine and 50 ppm fast.
fn daemon_clock() -> Arc<SkewedClock<OriginClock>> {
    Arc::new(SkewedClock {
        base: OriginClock,
        offset_ns: 3_700 * MS,
        drift_ppm: 50.0,
    })
}

fn p95(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 * 0.95) as usize).min(v.len() - 1)]
}

/// Two speakers on null outputs play a stream from a daemon whose clock
/// is offset and drifting; both hear each frame within 2 ms (p95) of
/// when it is due, judged against the true clock relation.
#[tokio::test]
async fn test_two_speakers_play_in_step_with_the_daemon() {
    let clock = daemon_clock();
    let ts = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let ts_port = ts.local_addr().unwrap().port();
    tokio::spawn(audio_ninja::timesync::serve(ts, clock.clone()));
    let server = RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock.clone(), ts_port).unwrap();
    let addr = server.local_addr().unwrap();
    tokio::spawn(server.clone().serve());

    let mut speakers = Vec::new();
    for id in ["left", "right"] {
        let config = SpeakerConfig {
            server: addr,
            id: id.into(),
            name: format!("Test {id}"),
            output: Some("null:1".into()),
            request: None,
        };
        speakers.push(Speaker::start(config).await.unwrap());
    }

    // Both appear as sinks.
    let mut ids = Vec::new();
    for _ in 0..50 {
        ids = server
            .speakers()
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>();
        if ids.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(ids, ["rtp:left", "rtp:right"]);
    let info = server.speakers().remove(0);
    assert_eq!(info.kind, SinkKind::NetworkSpeaker);
    assert_eq!(info.name, "Test left (network speaker)");

    // Play like the engine: 10 ms blocks written one lead ahead.
    let sinks: Vec<_> = ["left", "right"]
        .iter()
        .map(|id| server.open(id, RATE))
        .collect();
    let writer = {
        let clock = clock.clone();
        std::thread::spawn(move || {
            let mut sinks = sinks;
            for s in &sinks {
                s.shared().running.store(true, Ordering::Release);
            }
            let start = clock.now_ns() + 300 * MS;
            let block: Vec<f32> = (0..480).map(|i| (i as f32 / 48.0).sin() * 0.3).collect();
            for n in 0..400i64 {
                let pts = start + n * 10 * MS;
                while clock.now_ns() < pts - LEAD_NS {
                    std::thread::sleep(Duration::from_millis(1));
                }
                for s in sinks.iter_mut() {
                    s.write_timed(pts, &block);
                }
            }
            sinks
        })
    };

    // Judge every speaker against the true relation of the two clocks.
    let to_daemon = |local: i64| local + 3_700 * MS + (local as f64 * 50e-6) as i64;
    let mut errors = [Vec::new(), Vec::new()];
    let mut pair = Vec::new();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut now_err = Vec::new();
        for (i, sp) in speakers.iter().enumerate() {
            if let Some((due, heard)) = sp.last_heard() {
                let e = (to_daemon(heard) - due) as f64 / 1e6;
                errors[i].push(e.abs());
                now_err.push(e);
            }
        }
        if let [a, b] = now_err[..] {
            pair.push((a - b).abs());
        }
    }
    let sinks = writer.join().unwrap();

    for (i, sp) in speakers.iter().enumerate() {
        let st = sp.status();
        assert!(st.connected && st.clock_synced, "{st:?}");
        assert_eq!(st.output.as_deref(), Some("null:1"));
        assert!(st.playout.packets > 300, "{st:?}");
        assert!(
            errors[i].len() > 30,
            "speaker {i} reported too little: {st:?}"
        );
        let e = p95(errors[i].clone());
        eprintln!(
            "speaker {i}: p95 {e:.3} ms over {} reports, {} corrections, offset {:?} ms",
            errors[i].len(),
            st.playout.corrections,
            st.clock_offset_ms
        );
        assert!(e < 2.0, "speaker {i}: p95 error {e:.3} ms; {st:?}");
    }
    let d = p95(pair);
    assert!(d < 2.0, "speakers apart by {d:.3} ms (p95)");
    drop(sinks);

    // Goodbye: a speaker that stops leaves the list at once.
    let sp = speakers.pop().unwrap();
    sp.stop().await;
    for _ in 0..50 {
        if server.speakers().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(server.speakers().len(), 1);
}

#[tokio::test]
async fn test_speaker_rejects_a_bad_id() {
    let config = SpeakerConfig {
        server: "127.0.0.1:9".parse().unwrap(),
        id: "living room".into(),
        name: String::new(),
        output: Some("null:1".into()),
        request: None,
    };
    let err = Speaker::start(config).await.err().unwrap();
    assert!(err.to_string().contains("invalid speaker id"), "{err}");
}

#[test]
fn test_unknown_speaker_probes_as_not_connected() {
    let server = RtpServer::bind(
        "127.0.0.1:0".parse().unwrap(),
        Arc::new(ManualClock::new(0)),
        1,
    )
    .unwrap();
    let info = server.probe("garage");
    assert_eq!(info.id, "rtp:garage");
    assert!(info.name.contains("not connected"));
    assert_eq!(info.capabilities.max_channels, 1);
    assert!(server.speakers().is_empty());
}

#[test]
fn test_playout_survives_absurd_presentation_times() {
    // pts comes from the wire: the extremes are dropped or waited on,
    // never overflowed.
    for pts in [i64::MIN, i64::MIN + 1, -1, i64::MAX - 1, i64::MAX] {
        let clock = Arc::new(ManualClock::new(1_000 * MS));
        let (sink, _shared, _data) = recorder(1);
        let mut p = Playout::new(sink, clock.clone());
        p.push(packet(0, 480, 0.5, pts, 0));
        p.push(packet(480, 480, 0.5, pts, 0));
        p.tick(&same);
        clock.set(2_000 * MS);
        p.tick(&same);
        p.tick(&|t: i64| Some(t.saturating_add(i64::MAX / 2)));
    }
}
