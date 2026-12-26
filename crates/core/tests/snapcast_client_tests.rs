// SPDX-License-Identifier: Apache-2.0

//! Our Snapcast client playing from our Snapcast server, over real sockets
//! on localhost: what goes into the sink comes out of the engine's live
//! input.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use audio_ninja::clock::{Clock, MonotonicClock, SkewedClock};
use audio_ninja::live::{self, LiveRead};
use audio_ninja::receiver::snapcast;
use audio_ninja::receiver::synced::schedule::LEAD_NS;
use audio_ninja::receiver::synced::{Command, Event, Volume};
use audio_ninja::sink::codec::SinkCodec;
use audio_ninja::sink::snapcast::{SnapcastServer, SnapcastSink};
use audio_ninja::sink::SpeakerSink;

const MS: i64 = 1_000_000;
const ID: &str = "living-room";
const VOLUME: Volume = Volume {
    percent: 70,
    muted: false,
};

struct Rig {
    server: Arc<SnapcastServer>,
    /// The server's clock: far from the client's.
    theirs: Arc<dyn Clock>,
    ours: Arc<MonotonicClock>,
    events: mpsc::Receiver<Event>,
    commands: Option<mpsc::Sender<Command>>,
    client: JoinHandle<Result<(), String>>,
}

async fn rig() -> Rig {
    let ours = Arc::new(MonotonicClock::new());
    let theirs: Arc<dyn Clock> = Arc::new(SkewedClock {
        base: ours.clone(),
        offset_ns: 86_400_000 * MS,
        drift_ppm: 50.0,
    });
    let server = SnapcastServer::new(theirs.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(server.clone().serve(listener));

    let (tx, events) = mpsc::channel(1024);
    let (commands, mut orders) = mpsc::channel(8);
    let clock = ours.clone();
    let client = tokio::spawn(async move {
        let stream = TcpStream::connect(addr).await.unwrap();
        let hello = snapcast::hello(ID, "Living room");
        snapcast::run(stream, &hello, clock, VOLUME, &tx, &mut orders).await
    });
    let rig = Rig {
        server,
        theirs,
        ours,
        events,
        commands: Some(commands),
        client,
    };
    rig.connected(true).await;
    // The client learns the server's clock.
    tokio::time::sleep(Duration::from_millis(300)).await;
    rig
}

impl Rig {
    async fn connected(&self, want: bool) {
        for _ in 0..200 {
            if self.server.clients().len() == usize::from(want) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("waited for connected = {want}");
    }

    fn open(&self) -> SnapcastSink {
        let sink = self.server.open(ID, 48_000);
        sink.shared().running.store(true, Ordering::Release);
        sink
    }

    async fn event(&mut self) -> Event {
        tokio::time::timeout(Duration::from_secs(5), self.events.recv())
            .await
            .expect("an event within 5 s")
            .expect("connected")
    }
}

/// Noise, so that a frame lost, repeated or moved shows.
fn noise(frames: usize) -> Vec<i16> {
    let mut x = 0x1234_5678_u32;
    (0..frames)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 16) as i16 / 2
        })
        .collect()
}

/// Send `audio` in 20 ms blocks, heard from `lead` from now on.
fn send(rig: &Rig, sink: &mut SnapcastSink, audio: &[i16], lead: i64) -> i64 {
    let start = rig.theirs.now_ns() + lead;
    for (i, block) in audio.chunks(960).enumerate() {
        let block: Vec<f32> = block
            .iter()
            .map(|v| f32::from(*v) / f32::from(i16::MAX))
            .collect();
        sink.write_timed(start + i as i64 * 20 * MS, &block);
    }
    start
}

#[tokio::test]
async fn test_loopback_is_bit_exact() {
    for codec in [SinkCodec::Pcm, SinkCodec::Flac] {
        let mut rig = rig().await;
        rig.server.set_codec(ID, codec);
        let mut sink = rig.open();
        let sent = noise(48_000);
        send(&rig, &mut sink, &sent, 600 * MS);

        assert_eq!(
            rig.event().await,
            Event::Start {
                rate: 48_000,
                channels: 1
            }
        );
        // As the daemon does it: into the engine's live input.
        let (mut writer, mut input) = live::channel("Snapcast", 48_000, 1, 300);
        let int = |x: &f32| (x * 32_768.0) as i16;
        let (mut came, mut played) = (Vec::new(), Vec::new());
        while came.len() < sent.len() {
            match rig.event().await {
                Event::Frames(f) => {
                    writer.push(&f, 1, |x| x);
                    came.extend(f.iter().map(int));
                }
                e => panic!("{codec}: {e:?}"),
            }
            while let LiveRead::Block(b) = input.read_block(1024, 0) {
                played.extend(b.channels[0].iter().map(int));
            }
        }
        assert!(came == sent, "{codec}: what came is not what was sent");
        // A live input starts with its newest audio: less than a block and
        // a chunk of the beginning is left out. From there on, every frame.
        let start = sent.windows(32).position(|w| *w == played[..32]).unwrap();
        assert!(start < 1024 + 960, "{codec}: starts at {start}");
        assert!(played.len() > 30_000, "{codec}: {}", played.len());
        assert!(
            sent[start..][..played.len()] == played,
            "{codec}: what plays is not what was sent"
        );
        let stats = input.stats();
        assert_eq!((stats.overruns, stats.slipped_frames), (0, 0), "{codec}");
    }
}

#[tokio::test]
async fn test_audio_comes_when_the_server_says() {
    let mut rig = rig().await;
    let mut sink = rig.open();
    let sent = noise(24_000);
    let start = send(&rig, &mut sink, &sent, 800 * MS);
    let due = rig.ours.now_ns() + (start - rig.theirs.now_ns()) - LEAD_NS;
    assert!(matches!(rig.event().await, Event::Start { .. }));
    let mut came = 0;
    // A busy computer can be late with some of it, not with all of it, and
    // nothing may come early.
    let mut off = Vec::new();
    while came < sent.len() {
        match rig.event().await {
            Event::Frames(f) => {
                let at = came as i64 * 1_000_000_000 / 48_000;
                off.push(rig.ours.now_ns() - due - at);
                came += f.len();
            }
            e => panic!("{e:?}"),
        }
    }
    let best = *off.iter().min().unwrap();
    assert!((-2 * MS..30 * MS).contains(&best), "off by {best} ns");
}

#[tokio::test]
async fn test_opus_comes_out_as_loud() {
    let mut rig = rig().await;
    rig.server.set_codec(ID, SinkCodec::Opus);
    let mut sink = rig.open();
    let tone: Vec<i16> = (0..24_000)
        .map(|i| ((i as f32 * 0.0576).sin() * 16_000.0) as i16)
        .collect();
    send(&rig, &mut sink, &tone, 600 * MS);
    rig.event().await;
    let mut got = Vec::new();
    while got.len() < 20_000 {
        match rig.event().await {
            Event::Frames(f) => got.extend(f),
            e => panic!("{e:?}"),
        }
    }
    let rms = (got[4800..].iter().map(|x| x * x).sum::<f32>() / (got.len() - 4800) as f32).sqrt();
    let want = 16_000.0 / 32_768.0 / 2f32.sqrt();
    assert!((rms / want - 1.0).abs() < 0.05, "{rms} for {want}");
}

#[tokio::test]
async fn test_pause_stops_and_the_next_audio_starts() {
    let mut rig = rig().await;
    let mut sink = rig.open();
    send(&rig, &mut sink, &noise(48_000), 400 * MS);
    rig.event().await;
    // The engine pauses: the server starts the stream again.
    sink.shared().flush.store(true, Ordering::Release);
    while rig.event().await != Event::Stop {}
    tokio::time::sleep(Duration::from_millis(50)).await;
    send(&rig, &mut sink, &noise(9600), 400 * MS);
    assert!(matches!(rig.event().await, Event::Start { .. }));
    // Nothing follows, and nobody says so.
    while rig.event().await != Event::Stop {}
}

#[tokio::test]
async fn test_ends_on_either_side() {
    let mut rig = rig().await;
    rig.commands
        .as_ref()
        .unwrap()
        .send(Command::Volume(VOLUME))
        .await
        .unwrap();
    rig.commands = None;
    assert_eq!(rig.client.await.unwrap(), Ok(()));
    for _ in 0..200 {
        if rig.server.clients().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("still connected");
}

#[tokio::test]
async fn test_a_server_that_hangs_up() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { drop(listener.accept().await) });
    let (tx, _events) = mpsc::channel(8);
    let (_commands, mut orders) = mpsc::channel(8);
    let stream = TcpStream::connect(addr).await.unwrap();
    let clock = Arc::new(MonotonicClock::new());
    let hello = snapcast::hello(ID, "x");
    let r = snapcast::run(stream, &hello, clock, VOLUME, &tx, &mut orders).await;
    assert!(r.is_err());
}
