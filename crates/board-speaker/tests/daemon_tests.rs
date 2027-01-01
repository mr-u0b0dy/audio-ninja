// SPDX-License-Identifier: Apache-2.0

//! The speaker of a board against the daemon's side of the protocol, over UDP on one computer. An output that isn't
//! there takes the place of the board's: it asks for a buffer every 5 ms, as the hardware does.

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use audio_ninja::clock::{Clock, MonotonicClock, SkewedClock};
use audio_ninja::listener::{ListenerRequest, RenderMode};
use audio_ninja::sink::rtp::RtpServer;
use audio_ninja::sink::{SinkCodec, SpeakerSink};
use audio_ninja::timesync;
use audio_ninja_board_speaker::decoder::{Decoder, OpusDecode};
use audio_ninja_board_speaker::playout::{Playout, Stats};
use audio_ninja_board_speaker::session::{Event, Session};
use audio_ninja_board_speaker::sync::{Line, Sync};
use audio_ninja_board_speaker::Frame;

const RATE: u32 = 48_000;
const BUFFER: usize = 240;
const BUFFER_NS: i64 = 5_000_000;
/// The buffers in front of the one that is filled.
const QUEUE_NS: i64 = 5 * BUFFER_NS;

struct Opus(opus_pure::OpusDecoder);

impl OpusDecode for Opus {
    fn new(channels: usize) -> Option<Self> {
        opus_pure::OpusDecoder::new(RATE as i32, channels)
            .ok()
            .map(Self)
    }

    fn decode(&mut self, packet: &[u8], frames: usize, out: &mut [i16]) -> bool {
        matches!(self.0.decode_s16(packet, frames, out), Ok(n) if n == frames)
    }
}

struct Daemon {
    clock: Arc<MonotonicClock>,
    server: Arc<RtpServer>,
    addr: SocketAddr,
}

async fn daemon() -> Daemon {
    let clock = Arc::new(MonotonicClock::new());
    let sync = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = sync.local_addr().unwrap().port();
    tokio::spawn(timesync::serve(sync, clock.clone()));
    let server = RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock.clone(), port).unwrap();
    tokio::spawn(server.clone().serve());
    let addr = server.local_addr().unwrap();
    Daemon {
        clock,
        server,
        addr,
    }
}

/// What a board heard: each frame, and when, on the daemon's clock.
struct Heard {
    frames: Vec<(i64, Frame)>,
    stats: Stats,
    /// The fastest answer about the daemon's clock, in ns.
    round_trip: i64,
}

/// Keep asking for the daemon's clock in a thread of its own, as the firmware does: an answer's time is when it comes,
/// not when the thread that plays next looks. Returns the fastest answer, once `stop` is set.
fn ask_the_time(
    to: SocketAddr,
    clock: impl Clock + 'static,
    line: Arc<Mutex<Option<Line>>>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<i64> {
    std::thread::spawn(move || {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        s.connect(to).unwrap();
        let (mut sync, mut buf) = (Sync::default(), [0; 256]);
        while !stop.load(Ordering::Acquire) {
            if let Some(question) = sync.ask(clock.now_ns()) {
                s.send(&question).unwrap();
            }
            let wait = Duration::from_nanos(sync.wait(clock.now_ns()) as u64);
            let wait = wait.clamp(Duration::from_millis(2), Duration::from_millis(50));
            s.set_read_timeout(Some(wait)).unwrap();
            if let Ok(n) = s.recv(&mut buf) {
                let now = clock.now_ns();
                if sync.answer(&buf[..n], now) {
                    *line.lock().unwrap() = sync.line(now);
                }
            }
        }
        sync.round_trip().unwrap()
    })
}

/// Run a board with a clock of its own for `time`, as the firmware does.
fn board(
    daemon: &Daemon,
    mode: Option<&'static str>,
    time: Duration,
) -> std::thread::JoinHandle<Heard> {
    let (addr, real) = (daemon.addr, daemon.clock.clone());
    std::thread::spawn(move || {
        // It started long ago, and runs 60 ppm fast.
        let skewed = || SkewedClock {
            base: real.clone(),
            offset_ns: 86_400_000_000_000,
            drift_ppm: 60.0,
        };
        let clock = skewed();
        let media = UdpSocket::bind("127.0.0.1:0").unwrap();
        media.connect(addr).unwrap();
        media.set_nonblocking(true).unwrap();
        let (line, stop) = (Arc::default(), Arc::new(AtomicBool::new(false)));
        let mut asking = None;
        let mut session = Session::new("esp32-a1b2c3", "Board", mode, 30);
        let mut decoder = Decoder::<Opus>::default();
        let mut playout = Playout::new(RATE);
        let (mut frames, mut buf) = (Vec::new(), [0; 2_048]);
        let start = clock.now_ns();
        let mut done = start;
        while clock.now_ns() - start < time.as_nanos() as i64 {
            let now = clock.now_ns();
            if let Some(hello) = session.hello(now) {
                media.send(hello).unwrap();
            }
            while let Ok(n) = media.recv(&mut buf) {
                if let Some(Event::Media(p)) = session.receive(&buf[..n], clock.now_ns()) {
                    decoder.decode(&p, |p, channels, samples| {
                        playout.push(p, channels, samples)
                    });
                }
            }
            if let Some(port) = session.timesync_port() {
                asking.get_or_insert_with(|| {
                    ask_the_time(
                        (addr.ip(), port).into(),
                        skewed(),
                        Arc::clone(&line),
                        stop.clone(),
                    )
                });
            }
            // The output is done with a buffer: this is when it comes again.
            while done <= clock.now_ns() {
                let heard = done + QUEUE_NS;
                let at = line.lock().unwrap().map(|l: Line| l.to_daemon(heard));
                let mut out = [[0; 2]; BUFFER];
                playout.fill(&mut out, at);
                // The truth, which the board doesn't know.
                let truly = real.now_ns() + heard - clock.now_ns();
                let when = |i: usize| truly + (i as i64 * 1_000_000_000) / i64::from(RATE);
                frames.extend(out.into_iter().enumerate().map(|(i, f)| (when(i), f)));
                done += BUFFER_NS;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        media.send(session.bye()).unwrap();
        stop.store(true, Ordering::Release);
        Heard {
            frames,
            stats: playout.stats(),
            round_trip: asking.unwrap().join().unwrap(),
        }
    })
}

/// Play `samples` into `sink` at the pace of music, and say when the first frame is due, on the daemon's clock.
fn play(daemon: &Daemon, sink: &mut dyn SpeakerSink, samples: &[f32], channels: usize) -> i64 {
    sink.shared().running.store(true, Ordering::Release);
    let first = daemon.clock.now_ns() + 150_000_000;
    for (i, block) in samples.chunks(BUFFER * channels).enumerate() {
        let due = first + i as i64 * BUFFER_NS;
        sink.write_timed(due, block);
        let wait = due - 150_000_000 + BUFFER_NS - daemon.clock.now_ns();
        std::thread::sleep(Duration::from_nanos(wait.max(0) as u64));
    }
    first
}

async fn until(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..300 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} didn't happen");
}

/// Clicks a quarter of a second apart, the first after an eighth.
fn clicks(frames: usize, channels: usize) -> Vec<f32> {
    let sample = |i: usize| {
        if i / channels % 12_000 == 6_000 {
            0.9
        } else {
            0.0
        }
    };
    (0..frames * channels).map(sample).collect()
}

/// How far from its time each click was heard, in ns.
fn click_errors(heard: &Heard, first: i64) -> Vec<i64> {
    let loud = heard.frames.iter().filter(|(_, f)| f[0] > 15_000);
    let error = |at: &i64| (at - first).rem_euclid(250_000_000) - 125_000_000;
    loud.map(|(at, _)| error(at)).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_board_plays_its_channel_in_time() {
    let daemon = daemon().await;
    let board = board(&daemon, None, Duration::from_secs(4));
    until("the hello", || !daemon.server.speakers().is_empty()).await;
    let info = daemon.server.probe("esp32-a1b2c3");
    assert_eq!((info.id.as_str(), info.channels), ("rtp:esp32-a1b2c3", 1));
    tokio::time::sleep(Duration::from_millis(700)).await;
    let mut sink = daemon.server.open("esp32-a1b2c3", RATE);
    let first = tokio::task::block_in_place(|| play(&daemon, &mut sink, &clicks(96_000, 1), 1));
    let heard = tokio::task::spawn_blocking(|| board.join().unwrap())
        .await
        .unwrap();

    let errors = click_errors(&heard, first);
    assert_eq!(errors.len(), 8, "{errors:?}");
    let worst = errors.iter().map(|e| e.abs()).max().unwrap();
    // No clock can be known better than the fastest answer about it, and that is slow on a busy computer.
    let trip = heard.round_trip;
    assert!(worst < 1_000_000 + trip, "{errors:?}, {trip}");
    assert_eq!((heard.stats.lost_frames, heard.stats.late_packets), (0, 0));
    assert!(!daemon.server.probe("esp32-a1b2c3").name.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_board_plays_a_stereo_mix_in_opus() {
    let daemon = daemon().await;
    let board = board(&daemon, Some("stereo_zone"), Duration::from_secs(3));
    until("the hello", || !daemon.server.listeners().is_empty()).await;
    daemon.server.set_codec("esp32-a1b2c3", SinkCodec::Opus);
    tokio::time::sleep(Duration::from_millis(700)).await;
    let request = ListenerRequest::new(RenderMode::StereoZone);
    let mut sink = daemon.server.open_listener("esp32-a1b2c3", request, RATE);
    let tone = |i: usize| match i % 2 {
        0 => (i as f32 / 2.0 * 500.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.5,
        _ => 0.0,
    };
    let music: Vec<f32> = (0..96_000).map(tone).collect();
    tokio::task::block_in_place(|| play(&daemon, &mut sink, &music, 2));
    let heard = tokio::task::spawn_blocking(|| board.join().unwrap())
        .await
        .unwrap();
    let peak = |side: usize| {
        heard
            .frames
            .iter()
            .map(|(_, f)| f[side].unsigned_abs())
            .max()
    };
    assert!(
        (15_000..18_500).contains(&peak(0).unwrap()),
        "{:?}",
        peak(0)
    );
    assert!(peak(1).unwrap() < 1_500, "{:?}", peak(1));
    assert_eq!((heard.stats.lost_frames, heard.stats.late_packets), (0, 0));
}
