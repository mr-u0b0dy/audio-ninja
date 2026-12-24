// SPDX-License-Identifier: Apache-2.0

//! A sink that discards audio at real-time pace, for headless machines and tests.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{
    consume_into, ring_capacity, RingSink, SinkCapabilities, SinkInfo, SinkKind, SinkShared,
};

pub(super) fn info(channels: usize) -> SinkInfo {
    SinkInfo {
        id: if channels == 2 {
            "null".to_string()
        } else {
            format!("null:{channels}")
        },
        name: format!("Null output ({channels} ch)"),
        kind: SinkKind::Null,
        channels,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: channels,
            sample_rates: vec![44_100, 48_000, 88_200, 96_000, 192_000],
            stereo_zone: false,
        },
        clock_domain: "system".to_string(),
        is_default: false,
    }
}

/// Stops and joins the pacing thread when the sink is dropped.
struct PacingThread {
    alive: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for PacingThread {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub(super) fn open(channels: usize, sample_rate: u32) -> RingSink {
    let (producer, mut consumer) =
        rtrb::RingBuffer::<f32>::new(ring_capacity(sample_rate, channels));
    let shared = Arc::new(SinkShared::default());
    let alive = Arc::new(AtomicBool::new(true));

    let thread = {
        let shared = shared.clone();
        let alive = alive.clone();
        std::thread::Builder::new()
            .name("audio-ninja-null-sink".into())
            .spawn(move || {
                let mut scratch = vec![0.0f32; sample_rate as usize * channels];
                let started = Instant::now();
                let mut frames_due: u64 = 0;
                while alive.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(5));
                    // Pace against the wall clock so sleep jitter doesn't drift.
                    let target = (started.elapsed().as_secs_f64() * sample_rate as f64) as u64;
                    let n = ((target - frames_due) as usize).min(sample_rate as usize);
                    frames_due = target;
                    if n == 0 {
                        continue;
                    }
                    // These frames fell due over the last `n` frames of
                    // time; the first of them was "heard" that long ago.
                    let first_due = Instant::now()
                        .checked_sub(Duration::from_secs_f64(n as f64 / sample_rate as f64));
                    consume_into(
                        &mut consumer,
                        &shared,
                        &mut scratch[..n * channels],
                        channels,
                        first_due,
                    );
                }
            })
            .expect("spawn null sink thread")
    };

    RingSink {
        info: info(channels),
        sample_rate,
        producer,
        shared,
        _backend: Box::new(PacingThread {
            alive,
            thread: Some(thread),
        }),
    }
}
