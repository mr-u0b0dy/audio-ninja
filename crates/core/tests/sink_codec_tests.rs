// SPDX-License-Identifier: Apache-2.0

//! Opus and FLAC to network speakers and Snapcast clients: what goes over
//! the wire decodes to the audio that went in, due at the same time as
//! uncompressed audio, and takes the bandwidth it promises.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use audio_ninja::clock::{Clock, ManualClock, MonotonicClock};
use audio_ninja::sink::rtp::RtpServer;
use audio_ninja::sink::snapcast::proto as snap;
use audio_ninja::sink::snapcast::{SnapcastServer, BUFFER_MS};
use audio_ninja::sink::{SinkCapabilities, SinkCodec, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use audio_ninja::speaker::Playout;
use audio_ninja::speaker_proto::{self as proto, Control, MediaPacket, Payload};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream, UdpSocket};

const MS: i64 = 1_000_000;
/// What one engine block holds.
const BLOCK: usize = 1024;

fn frames_ns(frames: usize, rate: u32) -> i64 {
    (frames as i128 * 1_000_000_000 / rate as i128) as i64
}

fn tone(rate: u32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| 0.4 * (std::f32::consts::TAU * 500.0 * i as f32 / rate as f32).sin())
        .collect()
}

/// Chords over soft noise: harder to code than a tone, like music.
fn music(rate: u32, frames: usize) -> Vec<f32> {
    let mut seed = 1u32;
    (0..frames)
        .map(|i| {
            let t = i as f32 / rate as f32;
            let root = [110.0, 146.8, 98.0, 130.8][(t * 2.0) as usize % 4];
            let env = (-3.0 * (t * 2.0).fract()).exp();
            let chord: f32 = [1.0, 2.0, 2.5, 3.0, 4.0, 6.0, 9.0]
                .iter()
                .map(|h| (std::f32::consts::TAU * root * h * t).sin() / h)
                .sum();
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as f32 / 32_768.0 - 1.0;
            0.12 * chord * (0.4 + env) + 0.03 * noise * env
        })
        .collect()
}

/// How far `got` is from `want` in dB (signal to error).
fn snr(got: &[f32], want: &[f32]) -> f64 {
    let (mut err, mut sig) = (1e-12f64, 0.0f64);
    for (g, w) in got.iter().zip(want) {
        err += f64::from(g - w).powi(2);
        sig += f64::from(*w).powi(2);
    }
    10.0 * (sig / err).log10()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

// ===== Audio Ninja speakers =====

/// A speaker that only collects packets.
struct Listener {
    socket: UdpSocket,
}

impl Listener {
    async fn hello(server: &Arc<RtpServer>, id: &str, codecs: &[&str]) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        socket.connect(server.local_addr().unwrap()).await.unwrap();
        let hello = proto::encode_control(&Control::Hello {
            id: id.into(),
            name: String::new(),
            version: String::new(),
            codecs: codecs.iter().map(|c| c.to_string()).collect(),
            mode: None,
            facing: 0,
            latency_ms: 0,
            battery: None,
        });
        let mut buf = [0u8; 2048];
        socket.send(&hello).await.unwrap();
        let n = tokio::time::timeout(Duration::from_secs(5), socket.recv(&mut buf))
            .await
            .expect("a welcome")
            .unwrap();
        assert!(matches!(
            proto::decode_control(&buf[..n]),
            Ok(Control::Welcome { .. })
        ));
        Self { socket }
    }

    /// Every packet that arrives until none does for a while, and the bytes
    /// they took on the network (with IPv4 and UDP headers).
    async fn collect(&self) -> (Vec<MediaPacket>, usize) {
        let (mut out, mut bytes) = (Vec::new(), 0);
        let mut buf = [0u8; 2048];
        while let Ok(n) =
            tokio::time::timeout(Duration::from_millis(200), self.socket.recv(&mut buf)).await
        {
            let n = n.unwrap();
            bytes += n + 28;
            out.push(MediaPacket::decode(&buf[..n]).unwrap());
        }
        (out, bytes)
    }
}

async fn rtp_server() -> Arc<RtpServer> {
    let clock = Arc::new(MonotonicClock::new());
    let server = RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock, 1).unwrap();
    tokio::spawn(server.clone().serve());
    server
}

/// Write `audio` like the engine does, with the first frame due at `t0`.
/// Collected as it goes, so no socket buffer overflows.
async fn play(
    sink: &mut dyn SpeakerSink,
    to: &Listener,
    t0: i64,
    audio: &[f32],
) -> (Vec<MediaPacket>, usize) {
    let rate = sink.sample_rate();
    let (mut packets, mut bytes) = (Vec::new(), 0);
    let blocks: Vec<&[f32]> = audio.chunks(BLOCK).collect();
    for (g, group) in blocks.chunks(40).enumerate() {
        for (i, b) in group.iter().enumerate() {
            let at = (g * 40 + i) * BLOCK;
            assert_eq!(sink.write_timed(t0 + frames_ns(at, rate), b), b.len());
        }
        if (g + 1) * 40 >= blocks.len() {
            sink.end_of_stream();
        }
        let (p, n) = to.collect().await;
        packets.extend(p);
        bytes += n;
    }
    (packets, bytes)
}

type Recorded = Arc<Mutex<Vec<f32>>>;

/// A local output that keeps what it is given.
struct Recorder(SinkInfo, Arc<SinkShared>, Recorded);

impl SpeakerSink for Recorder {
    fn info(&self) -> &SinkInfo {
        &self.0
    }
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn shared(&self) -> &Arc<SinkShared> {
        &self.1
    }
    fn queued_frames(&self) -> usize {
        0
    }
    fn free_frames(&self) -> usize {
        1 << 20
    }
    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        self.2.lock().unwrap().extend_from_slice(samples);
        samples.len() / self.0.channels // whole frames, as every sink
    }
}

/// Play `packets` on a speaker: what it wrote, whose first frame is due
/// when the first packet is, and its statistics.
fn speaker_plays(packets: &[MediaPacket]) -> (Vec<f32>, audio_ninja::speaker::PlayoutStats) {
    let data = Recorded::default();
    let info = SinkInfo {
        id: "rec".into(),
        name: String::new(),
        kind: SinkKind::Null,
        channels: 1,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: 1,
            sample_rates: vec![48_000],
            stereo_zone: false,
        },
        clock_domain: String::new(),
        is_default: false,
        codec: None,
        local: None,
    };
    let clock = Arc::new(ManualClock::new(0));
    let sink = Recorder(info, Arc::default(), data.clone());
    let mut playout = Playout::new(Box::new(sink), clock.clone());
    for p in packets {
        clock.set(p.pts_ns - 100 * MS);
        playout.push(p.clone());
        playout.tick(&|t| Some(t));
    }
    clock.set(packets.last().unwrap().pts_ns + 1_000 * MS);
    playout.tick(&|t| Some(t));
    let out = data.lock().unwrap().clone();
    (out, playout.stats())
}

/// `audio` as heard from `t0` on, given what the speaker plays from the
/// first packet's time on.
fn heard_from(t0: i64, packets: &[MediaPacket], played: &[f32]) -> Vec<f32> {
    let skip = ((t0 - packets[0].pts_ns) as f64 * 48e3 / 1e9).round() as usize;
    played[skip..].to_vec()
}

#[tokio::test]
async fn test_opus_speaker_plays_the_audio_when_pcm_would() {
    for rate in [48_000, 44_100] {
        let server = rtp_server().await;
        let speaker = Listener::hello(&server, "wifi", &proto::CODECS).await;
        let st = server.set_codec("wifi", SinkCodec::Opus);
        assert_eq!((st.selected, st.active), (SinkCodec::Opus, SinkCodec::Opus));
        let mut sink = server.open("wifi", rate);
        let audio = tone(rate, rate as usize);
        let t0 = 10_000 * MS;
        let (packets, _) = play(&mut sink, &speaker, t0, &audio).await;
        assert!(packets
            .iter()
            .all(|p| matches!(p.payload, Payload::Opus(_)) && p.sample_rate == 48_000));

        let (played, stats) = speaker_plays(&packets);
        assert_eq!(stats.codec, Some(SinkCodec::Opus));
        assert_eq!((stats.late_packets, stats.lost_frames), (0, 0));
        let heard = heard_from(t0, &packets, &played);
        let want = tone(48_000, 48_000);
        assert!(heard.len() >= want.len(), "the end of the track is there");
        // Past the codec's start, up to where the resampler rings.
        let s = snr(&heard[4_800..47_500], &want[4_800..47_500]);
        assert!(s > 30.0, "{rate} Hz: {s:.1} dB; off by a sample is 24 dB");
        // The last 10 ms before the tone ends are not lost.
        assert!(rms(&heard[47_520..48_000]) > 0.2);
    }
}

#[tokio::test]
async fn test_a_speaker_without_opus_keeps_getting_pcm() {
    let server = rtp_server().await;
    server.set_codec("old", SinkCodec::Opus);
    assert_eq!(
        server.probe("old").codec.unwrap().active,
        SinkCodec::Opus,
        "unknown until it says hello"
    );
    let speaker = Listener::hello(&server, "old", &[]).await;
    let status = server.probe("old").codec.unwrap();
    assert_eq!(status.selected, SinkCodec::Opus);
    assert_eq!(status.active, SinkCodec::Pcm);
    assert_eq!(status.available, [SinkCodec::Pcm]);

    let mut sink = server.open("old", 44_100);
    let audio = tone(44_100, 4 * BLOCK);
    let (packets, _) = play(&mut sink, &speaker, 0, &audio).await;
    let mut pcm = Vec::new();
    for p in &packets {
        assert_eq!(p.sample_rate, 44_100);
        match &p.payload {
            Payload::Pcm(s) => pcm.extend(s.iter().map(|&x| proto::from_l16(x))),
            other => panic!("{other:?} to a speaker that has no Opus"),
        }
    }
    assert!(snr(&pcm, &audio) > 80.0);
}

#[tokio::test]
async fn test_changing_the_codec_restarts_the_speaker_stream() {
    let server = rtp_server().await;
    let speaker = Listener::hello(&server, "s", &proto::CODECS).await;
    let mut sink = server.open("s", 48_000);
    let audio = tone(48_000, 8 * BLOCK);
    let (pcm, _) = play(&mut sink, &speaker, 0, &audio).await;
    server.set_codec("s", SinkCodec::Opus);
    let t1 = frames_ns(audio.len(), 48_000);
    let (opus, _) = play(&mut sink, &speaker, t1, &audio).await;
    assert!(matches!(pcm[0].payload, Payload::Pcm(_)));
    assert!(matches!(opus[0].payload, Payload::Opus(_)));
    assert_ne!(opus[0].epoch, pcm[0].epoch, "the speaker starts over");
    assert!(opus[0].marker && !opus[1].marker);

    // A flush (seek, pause) starts the coder over as well: the first packet
    // after it carries only new audio.
    sink.write_timed(t1 * 2, &audio[..100]);
    assert!(sink.shared().flush_and_wait(Duration::from_secs(2)));
    let t2 = 60_000 * MS;
    let (after, _) = play(&mut sink, &speaker, t2, &audio).await;
    assert_ne!(after[0].epoch, opus[0].epoch);
    assert_eq!(after[0].pts_ns, t2 - 6_500_000);
    server.set_codec("s", SinkCodec::Pcm);
    assert_eq!(server.probe("s").codec.unwrap().selected, SinkCodec::Pcm);
}

#[tokio::test]
async fn test_lost_opus_packets_are_concealed() {
    let server = rtp_server().await;
    let speaker = Listener::hello(&server, "s", &proto::CODECS).await;
    server.set_codec("s", SinkCodec::Opus);
    let mut sink = server.open("s", 48_000);
    let t0 = 1_000 * MS;
    let (mut packets, _) = play(&mut sink, &speaker, t0, &tone(48_000, 48_000)).await;
    let last = packets.len() - 1;
    packets.remove(20);
    let (played, stats) = speaker_plays(&packets);
    assert_eq!(stats.lost_frames, 960);
    assert_eq!(played.len(), (last + 1) * 960);
    let gap = &played[20 * 960..21 * 960];
    let level = rms(gap) / rms(&played[18 * 960..19 * 960]);
    assert!((0.5..1.2).contains(&level), "level in the gap: {level:.2}");
}

/// Broken packets that still look like Opus must not stop a speaker.
#[test]
fn test_playout_survives_broken_opus() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut packets = Vec::new();
    let mut ts = 0u32;
    for i in 0..3_000 {
        let len = 1 + (next() % 300) as usize;
        let payload = Payload::Opus((0..len).map(|_| next() as u8).collect());
        let frames = payload.frames();
        let mut wire = Vec::new();
        MediaPacket {
            sequence: i as u16,
            timestamp: ts,
            ssrc: 1,
            marker: false,
            pts_ns: 200 * MS + frames_ns(ts as usize, 48_000),
            sample_rate: 48_000,
            epoch: 0,
            payload,
        }
        .encode(&mut wire);
        if let Ok(p) = MediaPacket::decode(&wire) {
            // Some go missing, so concealment runs on broken state too.
            if next() % 10 != 0 {
                packets.push(p);
            }
            ts += frames as u32;
        }
    }
    assert!(packets.len() > 500);
    let (played, _) = speaker_plays(&packets);
    assert!(played.iter().all(|x| (-1.0..=1.0).contains(x)));
}

// ===== Snapcast =====

async fn snap_server() -> (Arc<SnapcastServer>, SocketAddr) {
    let server = SnapcastServer::new(Arc::new(MonotonicClock::new()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(server.clone().serve(listener));
    (server, addr)
}

async fn snap_client(addr: SocketAddr, id: &str) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let hello = snap::Hello {
        id: id.into(),
        ..snap::Hello::default()
    };
    let json = serde_json::to_string(&hello).unwrap();
    let msg = snap::message(snap::HELLO, 0, &snap::string_payload(&json));
    stream.write_all(&msg).await.unwrap();
    stream
}

/// One stream as the client saw it.
#[derive(Default)]
struct SnapStream {
    codec: String,
    header: Vec<u8>,
    chunks: Vec<(i64, Vec<u8>)>,
    /// Bytes on the TCP connection, message headers included.
    bytes: usize,
}

/// Everything the client is sent until it has been quiet for a while, one
/// entry per codec header.
async fn snap_collect(stream: &mut TcpStream) -> Vec<SnapStream> {
    let mut out: Vec<SnapStream> = Vec::new();
    while let Ok(m) =
        tokio::time::timeout(Duration::from_millis(300), snap::read_message(stream)).await
    {
        let (base, payload) = m.unwrap();
        match base.kind {
            snap::CODEC_HEADER => {
                let (codec, header) = snap::parse_codec_header(&payload).unwrap();
                out.push(SnapStream {
                    codec: codec.into(),
                    header: header.to_vec(),
                    ..SnapStream::default()
                });
            }
            snap::WIRE_CHUNK => {
                let s = out.last_mut().expect("a header first");
                let (ts, data) = snap::parse_wire_chunk(&payload).unwrap();
                s.chunks.push((ts, data.to_vec()));
                s.bytes += snap::BASE_LEN + payload.len();
            }
            _ => {}
        }
    }
    out
}

fn write_all(sink: &mut dyn SpeakerSink, t0: i64, audio: &[f32]) {
    for (i, b) in audio.chunks(BLOCK).enumerate() {
        sink.write_timed(t0 + frames_ns(i * BLOCK, sink.sample_rate()), b);
    }
    sink.end_of_stream();
}

fn decode_flac(header: &[u8], chunks: &[(i64, Vec<u8>)]) -> Vec<f32> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.flac");
    let mut file = header.to_vec();
    chunks.iter().for_each(|(_, c)| file.extend_from_slice(c));
    std::fs::write(&path, file).unwrap();
    let mut d = audio_ninja::decode::FileDecoder::open(&path).unwrap();
    let mut out = Vec::new();
    while let Ok(Some(b)) = d.read_block(4096) {
        out.extend_from_slice(&b.channels[0]);
    }
    out
}

fn decode_opus(chunks: &[(i64, Vec<u8>)]) -> Vec<f32> {
    let mut d = opus_pure::OpusDecoder::new(48_000, 1).unwrap();
    let mut out = Vec::new();
    for (_, c) in chunks {
        let mut pcm = [0.0; 960];
        assert_eq!(d.decode(c, 960, &mut pcm).unwrap(), 960);
        out.extend_from_slice(&pcm);
    }
    out
}

#[tokio::test]
async fn test_snapcast_client_gets_flac_and_opus() {
    let (server, addr) = snap_server().await;
    server.set_codec("c", SinkCodec::Flac);
    let mut client = snap_client(addr, "c").await;
    let hello = snap_collect(&mut client).await;
    assert_eq!(hello[0].codec, "flac", "told the codec on connecting");

    let audio = tone(44_100, 44_100);
    let mut sink = server.open("c", 44_100);
    let t0 = 5_000 * MS;
    write_all(&mut sink, t0, &audio);
    let flac = snap_collect(&mut client).await.remove(0);
    assert_eq!(flac.codec, "flac");
    assert_eq!((&flac.header[..4], flac.header.len()), (&b"fLaC"[..], 42));
    for (i, (ts, _)) in flac.chunks.iter().enumerate() {
        let due = t0 + frames_ns(i * BLOCK, 44_100) - BUFFER_MS * MS;
        assert!((ts - due).abs() < 2_000, "chunk {i}: {ts}, not {due}");
    }
    let got = decode_flac(&flac.header, &flac.chunks);
    assert_eq!(got.len(), audio.len(), "every frame");
    assert!(snr(&got, &audio) > 80.0, "16-bit exact");

    // Changing the codec: a new header, then audio in it, 48 kHz.
    let st = server.set_codec("c", SinkCodec::Opus);
    assert_eq!(st.active, SinkCodec::Opus);
    let t1 = 20_000 * MS;
    write_all(&mut sink, t1, &audio);
    let opus = snap_collect(&mut client).await;
    assert_eq!(opus.len(), 1);
    assert_eq!(opus[0].codec, "opus");
    let mut header = 0x4F50_5553u32.to_le_bytes().to_vec();
    header.extend_from_slice(&48_000u32.to_le_bytes());
    header.extend_from_slice(&[16, 0, 1, 0]);
    assert_eq!(opus[0].header, header);
    let pcm = decode_opus(&opus[0].chunks);
    let first = opus[0].chunks[0].0 + BUFFER_MS * MS;
    let skip = ((t1 - first) as f64 * 48e3 / 1e9).round() as usize;
    let want = tone(48_000, 48_000);
    let s = snr(&pcm[skip + 4_800..skip + 47_500], &want[4_800..47_500]);
    assert!(s > 30.0, "{s:.1} dB");

    // A flush restarts the stream in the same codec.
    assert!(sink.shared().flush_and_wait(Duration::from_secs(2)));
    let restarted = snap_collect(&mut client).await;
    assert_eq!(restarted[0].codec, "opus");
    // A client that comes back is told what it will get.
    drop(client);
    let mut client = snap_client(addr, "c").await;
    assert_eq!(snap_collect(&mut client).await[0].codec, "opus");
}

/// What each codec takes on the network, for one channel of music-like
/// audio at 48 kHz. `cargo test --test sink_codec_tests bandwidth -- --nocapture`
/// prints the numbers quoted in the docs.
#[tokio::test]
async fn test_bandwidth_per_channel() {
    const SECS: usize = 5;
    let audio = music(48_000, SECS * 48_000);
    let kbps = |bytes: usize| (bytes * 8) as f64 / 1000.0 / SECS as f64;

    let server = rtp_server().await;
    let speaker = Listener::hello(&server, "s", &proto::CODECS).await;
    let mut rtp = Vec::new();
    for codec in [SinkCodec::Pcm, SinkCodec::Opus] {
        server.set_codec("s", codec);
        let mut sink = server.open("s", 48_000);
        let (_, bytes) = play(&mut sink, &speaker, 0, &audio).await;
        eprintln!("network speaker, {codec}: {:.0} kbit/s", kbps(bytes));
        rtp.push(kbps(bytes));
    }
    assert!((768.0..840.0).contains(&rtp[0]), "PCM {rtp:?}");
    assert!((60.0..140.0).contains(&rtp[1]), "Opus {rtp:?}");

    let (server, addr) = snap_server().await;
    let mut client = snap_client(addr, "c").await;
    snap_collect(&mut client).await;
    let mut sink = server.open("c", 48_000);
    let mut snapcast = Vec::new();
    for codec in SinkCodec::ALL {
        server.set_codec("c", codec);
        let mut bytes = 0;
        // In parts: the client's queue holds about ten seconds.
        for (i, part) in audio.chunks(48_000).enumerate() {
            let t0 = (i as i64) * 1_000 * MS;
            for (j, b) in part.chunks(BLOCK).enumerate() {
                sink.write_timed(t0 + frames_ns(j * BLOCK, 48_000), b);
            }
            let got = drain_bytes(&mut client).await;
            bytes += got;
        }
        eprintln!("Snapcast, {codec}: {:.0} kbit/s", kbps(bytes));
        snapcast.push(kbps(bytes));
    }
    assert!((768.0..800.0).contains(&snapcast[0]), "PCM {snapcast:?}");
    assert!(snapcast[1] < 0.85 * snapcast[0], "FLAC {snapcast:?}");
    assert!((60.0..130.0).contains(&snapcast[2]), "Opus {snapcast:?}");
}

/// Bytes of wire chunks until the client is sent nothing for a while.
async fn drain_bytes(stream: &mut TcpStream) -> usize {
    let mut bytes = 0;
    while let Ok(m) =
        tokio::time::timeout(Duration::from_millis(100), snap::read_message(stream)).await
    {
        let (base, payload) = m.unwrap();
        if base.kind == snap::WIRE_CHUNK {
            bytes += snap::BASE_LEN + payload.len();
        }
    }
    bytes
}

/// The stock Snapcast client decodes and plays all three codecs. Skipped
/// where `snapclient` is not installed.
#[tokio::test]
async fn test_stock_snapclient_plays_every_codec() {
    let version = std::process::Command::new("snapclient")
        .arg("--version")
        .output();
    let Ok(version) = version else {
        eprintln!("skipped: snapclient is not installed");
        return;
    };
    eprintln!("{}", String::from_utf8_lossy(&version.stdout));
    let checks = SinkCodec::ALL.map(|c| tokio::spawn(stock_client_plays(c)));
    for c in checks {
        c.await.unwrap();
    }
}

async fn stock_client_plays(codec: SinkCodec) {
    let clock = Arc::new(MonotonicClock::new());
    let server = SnapcastServer::new(clock.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    tokio::spawn(server.clone().serve(listener));
    server.set_codec("stock", codec);

    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.pcm");
    let mut client = std::process::Command::new("snapclient")
        .args(["--host", "127.0.0.1", "--port", &port, "--hostID", "stock"])
        .args(["--logsink", "null", "--player"])
        .arg(format!("file:filename={}", out.display()))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if !server.clients().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let mut sink = server.open("stock", 48_000);
    let info = server.probe("stock");
    assert_eq!(info.codec.unwrap().active, codec);
    let shared = sink.shared().clone();
    let clock_ = clock.clone();
    let writer = tokio::task::spawn_blocking(move || {
        let audio = tone(48_000, 4 * 48_000);
        let t0 = clock_.now_ns() + 400 * MS;
        sink.shared().running.store(true, Ordering::Release);
        for (i, b) in audio.chunks(BLOCK).enumerate() {
            let pts = t0 + frames_ns(i * BLOCK, 48_000);
            while clock_.now_ns() < pts - sink.lead_ns() {
                std::thread::sleep(Duration::from_millis(2));
            }
            sink.write_timed(pts, b);
        }
        sink.end_of_stream();
    });
    writer.await.unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    let _ = client.kill();
    let _ = client.wait();
    assert_eq!(shared.device_errors.load(Ordering::Relaxed), 0);

    // Mono 16-bit samples. The client keeps time by stretching a little, so
    // look at the tone, not at samples: 20 ms pieces at the right level
    // and frequency.
    let raw = std::fs::read(&out).unwrap_or_default();
    let pcm: Vec<f32> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b) as f32 / 32_768.0)
        .collect();
    let good = pcm
        .as_chunks::<960>()
        .0
        .iter()
        .filter(|c| {
            let crossings = c.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            (0.26..0.31).contains(&rms(c.as_slice())) && (9..=11).contains(&crossings)
        })
        .count();
    eprintln!("{codec}: {good} of 200 pieces, {} samples", pcm.len());
    assert!(good > 100, "{codec}: {good} good pieces of 20 ms");
}
