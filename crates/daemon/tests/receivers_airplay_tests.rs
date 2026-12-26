// SPDX-License-Identifier: Apache-2.0

//! The AirPlay 1 receiver driven the way a sender does it: RTSP over a real
//! TCP connection, audio, sync and timing over real UDP sockets. Loopback
//! only: no real iPhone or Mac.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tower::util::ServiceExt;

use audio_ninja::artwork::Artwork;
use audio_ninja::receiver::raop::audio::alac_uncompressed;
use audio_ninja::receiver::raop::dmap;
use audio_ninja::receiver::raop::packets::{ns_to_ntp, sender as wire, Sync};
use audio_ninja_daemon::audio_engine::{AudioEngineHandle, OutputTap, PlayState};
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::receivers::{self, raop::RaopReceiver, Receiver, ReceiverHub};
use audio_ninja_daemon::{api, AppState, OutputKind};

const RATE: u32 = 44_100;
const FRAMES: u32 = 352;
/// How far ahead the sender sends, frames. Real ones use about 2 s.
const AHEAD: u32 = RATE * 3 / 4;
const ALAC: &str = "a=rtpmap:96 AppleLossless\r\na=fmtp:96 352 0 16 40 10 14 2 255 0 0 44100\r\n";
const PCM: &str = "a=rtpmap:96 L16/44100/2\r\n";

struct Rig {
    app: Router,
    state: AppState,
    receiver: Arc<RaopReceiver>,
    audio: AudioEngineHandle,
    port: u16,
    dir: tempfile::TempDir,
}

async fn rig_in(dir: tempfile::TempDir) -> Rig {
    let store = ConfigStore::new(dir.path().join("daemon.toml"));
    let mut state = AppState::with_config(OutputKind::Null, store);
    let receiver = Arc::new(RaopReceiver::new(false));
    state.receivers = Arc::new(ReceiverHub::with(vec![receiver.clone()]));
    let app = Router::new()
        .route(
            "/api/v1/receivers",
            get(receivers::list).post(receivers::set_policy),
        )
        .route(
            "/api/v1/receivers/{id}",
            get(receivers::get_one).post(receivers::update),
        )
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .with_state(state.clone());
    let audio = state.engine.read().await.audio();
    Rig {
        app,
        state,
        receiver,
        audio,
        port: 0,
        dir,
    }
}

/// A daemon with the receiver on, on a port of its own.
async fn rig() -> Rig {
    let mut rig = rig_in(tempfile::tempdir().unwrap()).await;
    for _ in 0..5 {
        let port = std::net::TcpListener::bind("0.0.0.0:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (code, _) = rig
            .api(
                "POST",
                "/api/v1/receivers/airplay",
                Some(json!({ "enabled": true, "port": port, "name": "Den" })),
            )
            .await;
        if code == StatusCode::OK {
            rig.port = port;
            return rig;
        }
    }
    panic!("no free port");
}

impl Rig {
    async fn api(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if body.is_some() {
            req = req.header("content-type", "application/json");
        }
        let body = body.map_or(Body::empty(), |v| Body::from(v.to_string()));
        let resp = self
            .app
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn view(&self) -> Value {
        self.api("GET", "/api/v1/receivers", None).await.1
    }

    /// Load a file of silence and play it, as someone at the computer does.
    async fn play_file(&self) {
        let path = self.dir.path().join("own.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..48_000 * 2 * 20 {
            w.write_sample(0i16).unwrap();
        }
        w.finalize().unwrap();
        let body = json!({ "file_path": path });
        let (code, _) = self
            .api("POST", "/api/v1/transport/load-file", Some(body))
            .await;
        assert_eq!(code, StatusCode::OK);
        self.api("POST", "/api/v1/transport/play", Some(json!({})))
            .await;
        self.until("the file plays", |r| {
            r.audio.snapshot().state == PlayState::Playing
        })
        .await;
    }

    async fn until(&self, what: &str, ok: impl Fn(&Rig) -> bool) {
        let give_up = Instant::now() + Duration::from_secs(10);
        while !ok(self) {
            assert!(
                Instant::now() < give_up,
                "waited for: {what}; {:?}",
                self.audio.snapshot()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn playing_live(&self) {
        self.until("the sender's audio plays", |r| {
            let s = r.audio.snapshot();
            s.state == PlayState::Playing && s.live.is_some()
        })
        .await;
    }
}

struct Answer {
    code: u16,
    head: String,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .filter_map(|l| l.split_once(": "))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v)
    }
}

/// The RTSP side of a sender.
struct Phone {
    tcp: TcpStream,
    cseq: u32,
}

impl Phone {
    async fn connect(rig: &Rig) -> Self {
        let tcp = TcpStream::connect(("127.0.0.1", rig.port)).await.unwrap();
        Self { tcp, cseq: 0 }
    }

    async fn send(&mut self, method: &str, headers: &str, body: &[u8]) -> Answer {
        self.send_to(method, "rtsp://127.0.0.1/1", headers, body)
            .await
    }

    async fn send_to(&mut self, method: &str, uri: &str, headers: &str, body: &[u8]) -> Answer {
        self.cseq += 1;
        let mut req = format!(
            "{method} {uri} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: test/1\r\n{headers}",
            self.cseq
        );
        if !body.is_empty() {
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("\r\n");
        let mut out = req.into_bytes();
        out.extend(body);
        self.tcp.write_all(&out).await.unwrap();
        self.answer().await.expect("an answer")
    }

    /// The next answer, or `None` once the connection is closed.
    async fn answer(&mut self) -> Option<Answer> {
        let mut got = Vec::new();
        let read = async {
            loop {
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let mut a = Answer {
                        code: head[9..12].parse().unwrap(),
                        head: head.to_string(),
                        body: body.to_string(),
                    };
                    let need = a
                        .header("Content-Length")
                        .map_or(0, |v| v.parse::<usize>().unwrap());
                    if body.len() >= need {
                        a.body.truncate(need);
                        return Some(a);
                    }
                }
                let mut b = [0; 1024];
                match self.tcp.read(&mut b).await {
                    Ok(n) if n > 0 => got.extend_from_slice(&b[..n]),
                    _ => return None,
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(5), read)
            .await
            .expect("an answer in time")
    }

    async fn announce(&mut self, media: &str) -> Answer {
        let sdp = format!(
            "v=0\r\no=iTunes 1 0 IN IP4 127.0.0.1\r\ns=iTunes\r\ni=Test phone\r\n\
             c=IN IP4 127.0.0.1\r\nt=0 0\r\nm=audio 0 RTP/AVP 96\r\n{media}"
        );
        self.send(
            "ANNOUNCE",
            "Content-Type: application/sdp\r\n",
            sdp.as_bytes(),
        )
        .await
    }

    /// Announce and set up; the stream sends `media`.
    async fn set_up(&mut self, media: &'static str) -> Stream {
        let a = self.announce(media).await;
        assert_eq!(a.code, 200, "{}", a.head);
        let audio = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let control = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let timing = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let s = self
            .send(
                "SETUP",
                &format!(
                    "Transport: RTP/AVP/UDP;unicast;interleaved=0-1;mode=record;control_port={};\
                     timing_port={}\r\n",
                    control.local_addr().unwrap().port(),
                    timing.local_addr().unwrap().port()
                ),
                b"",
            )
            .await;
        assert_eq!(s.code, 200, "{}", s.head);
        assert!(s.header("Session").is_some());
        let transport = s.header("Transport").unwrap().to_string();
        let port = |key: &str| -> SocketAddr {
            let v = transport
                .split(';')
                .find_map(|p| p.strip_prefix(&format!("{key}=")))
                .unwrap();
            format!("127.0.0.1:{v}").parse().unwrap()
        };
        audio.connect(port("server_port")).await.unwrap();
        control.connect(port("control_port")).await.unwrap();
        timing.connect(port("timing_port")).await.unwrap();
        Stream {
            inner: Arc::new(StreamInner {
                audio,
                control,
                timing,
                pcm: media == PCM,
                started: Instant::now(),
                asked_time: Mutex::default(),
                resent: Mutex::default(),
            }),
        }
    }

    async fn record(&mut self, seq: u16) {
        let info = format!("Range: npt=0-\r\nRTP-Info: seq={seq};rtptime=0\r\n");
        let a = self.send("RECORD", &info, b"").await;
        assert_eq!(a.code, 200);
        assert!(a.header("Audio-Latency").is_some());
    }

    async fn volume(&mut self, db: &str) -> u16 {
        self.send(
            "SET_PARAMETER",
            "Content-Type: text/parameters\r\n",
            format!("volume: {db}\r\n").as_bytes(),
        )
        .await
        .code
    }
}

struct StreamInner {
    audio: UdpSocket,
    control: UdpSocket,
    timing: UdpSocket,
    pcm: bool,
    started: Instant,
    asked_time: Mutex<u32>,
    resent: Mutex<Vec<u16>>,
}

/// The UDP side of a sender. Its clock starts 1000 s in.
#[derive(Clone)]
struct Stream {
    inner: Arc<StreamInner>,
}

impl StreamInner {
    fn now_ns(&self) -> i64 {
        1_000_000_000_000 + self.started.elapsed().as_nanos() as i64
    }

    /// Packet `n`: a tone, or `level` held.
    fn packet(&self, seq: u16, rtp_time: u32, first: bool, level: Option<f32>) -> Vec<u8> {
        let samples: Vec<i16> = (0..FRAMES)
            .flat_map(|i| {
                // 441 Hz: 100 frames a period.
                let t = (rtp_time.wrapping_add(i) % 100) as f32 / 100.0;
                let v = level.unwrap_or_else(|| 0.5 * (std::f32::consts::TAU * t).sin());
                [(v * 32_767.0) as i16; 2]
            })
            .collect();
        let payload = if self.pcm {
            samples.iter().flat_map(|s| s.to_be_bytes()).collect()
        } else {
            alac_uncompressed(&samples, FRAMES)
        };
        wire::audio(seq, rtp_time, first, &payload)
    }
}

impl Stream {
    /// Send from packet `first` on, in real time, until dropped. Packets in
    /// `lose` are not sent at first.
    fn play(&self, first: u16, rtp_base: u32, level: Option<f32>, lose: &[u16]) -> Playing {
        let me = self.inner.clone();
        let lose: HashSet<u16> = lose.iter().copied().collect();
        let task = tokio::spawn(async move {
            let begun = me.now_ns();
            let rtp_of = |seq: u16| rtp_base + u32::from(seq.wrapping_sub(first)) * FRAMES;
            let mut seq = first;
            let mut sync_at = 0;
            loop {
                let elapsed = me.now_ns() - begun;
                if elapsed >= sync_at {
                    sync_at += 1_000_000_000;
                    let played = (elapsed as i128 * i128::from(RATE) / 1_000_000_000) as u32;
                    let next = rtp_base.wrapping_add(played);
                    let s = Sync {
                        heard: next.wrapping_sub(AHEAD),
                        ntp: ns_to_ntp(begun + elapsed),
                        next,
                    };
                    let _ = me.control.send(&wire::sync(s, elapsed < 1_000_000)).await;
                }
                while i64::from(rtp_of(seq) - rtp_base) * 1_000_000_000 / i64::from(RATE) <= elapsed
                {
                    if !lose.contains(&seq) {
                        let p = me.packet(seq, rtp_of(seq), seq == first, level);
                        let _ = me.audio.send(&p).await;
                    }
                    seq = seq.wrapping_add(1);
                }
                let mut b = [0; 64];
                tokio::select! {
                    Ok(n) = me.timing.recv(&mut b) => {
                        if let Some(r) = wire::timing_reply(&b[..n], ns_to_ntp(me.now_ns())) {
                            *me.asked_time.lock().unwrap() += 1;
                            let _ = me.timing.send(&r).await;
                        }
                    }
                    () = tokio::time::sleep(Duration::from_millis(4)) => {}
                }
                while let Ok(n) = me.control.try_recv(&mut b) {
                    let Some((from, count)) = wire::parse_resend_request(&b[..n]) else {
                        continue;
                    };
                    for i in 0..count {
                        let s = from.wrapping_add(i);
                        me.resent.lock().unwrap().push(s);
                        let p = me.packet(s, rtp_of(s), s == first, level);
                        let _ = me.control.send(&wire::resent(&p)).await;
                    }
                }
            }
        });
        Playing(task)
    }
}

/// Stops sending when dropped.
struct Playing(tokio::task::JoinHandle<()>);

impl Drop for Playing {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn tap(audio: &AudioEngineHandle) -> OutputTap {
    let t: OutputTap = Arc::new(Mutex::new(Default::default()));
    audio.set_tap(Some(t.clone()));
    t
}

/// The loudest output channel since the tap was set.
fn heard(tap: &OutputTap) -> Vec<f32> {
    let t = tap.lock().unwrap();
    let peak = |c: &[f32]| c.iter().fold(0f32, |m, x| m.max(x.abs()));
    t.sinks
        .iter()
        .flat_map(|(_, channels)| channels)
        .max_by(|a, b| peak(a).total_cmp(&peak(b)))
        .cloned()
        .unwrap_or_default()
}

/// Where a run of audio starts and ends.
fn loud_part(x: &[f32]) -> (usize, usize) {
    let loud = |v: &f32| v.abs() > 0.02;
    (
        x.iter().position(loud).unwrap_or(0),
        x.iter().rposition(loud).unwrap_or(0),
    )
}

/// The longest silence inside the audio, in samples.
fn longest_hole(x: &[f32]) -> usize {
    let (a, b) = loud_part(x);
    x[a..=b]
        .split(|v| v.abs() > 0.002)
        .map(<[f32]>::len)
        .max()
        .unwrap_or(0)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sender_connects_and_its_music_plays() {
    let rig = rig().await;
    let tap = tap(&rig.audio);
    let mut phone = Phone::connect(&rig).await;
    let a = phone.send("OPTIONS", "", b"").await;
    assert_eq!((a.code, a.header("CSeq")), (200, Some("1")));
    assert!(a.header("Public").unwrap().contains("ANNOUNCE"));

    let stream = phone.set_up(ALAC).await;
    phone.record(65_500).await;
    assert_eq!(phone.volume("-6.000000").await, 200);
    let mut song = dmap::item(b"minm", b"Song");
    song.extend(dmap::item(b"asar", b"The Band"));
    let a = phone
        .send(
            "SET_PARAMETER",
            "Content-Type: application/x-dmap-tagged\r\nRTP-Info: rtptime=0\r\n",
            &dmap::item(b"mlit", &song),
        )
        .await;
    assert_eq!(a.code, 200);
    // The sequence numbers wrap on the way.
    let started = Instant::now();
    let _playing = stream.play(65_500, u32::MAX - 100_000, None, &[]);
    rig.playing_live().await;
    // It waits until the sender's clock says so: 750 ms after sending, less
    // what the engine needs.
    assert!(started.elapsed() > Duration::from_millis(400));

    let v = rig.view().await;
    assert_eq!(v["receivers"][0]["state"], "active");
    assert_eq!(v["active"]["receiver"], "airplay");
    assert_eq!(v["active"]["sender"]["name"], "Test phone");
    assert_eq!(v["active"]["track"]["title"], "Song");
    assert_eq!(v["active"]["track"]["artist"], "The Band");

    phone
        .send(
            "SET_PARAMETER",
            "Content-Type: text/parameters\r\n",
            b"progress: 1000/45100/2206000\r\n",
        )
        .await;
    rig.until("the volume is taken over", |r| {
        r.audio.snapshot().processing.volume_db == -6.0
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(
        rig.view().await["active"]["track"]["duration_ms"],
        json!(50_000)
    );
    assert_eq!(rig.audio.snapshot().live.unwrap().stats.underflows, 0);
    assert!(*stream.inner.asked_time.lock().unwrap() >= 4);

    let a = phone.send("TEARDOWN", "", b"").await;
    assert_eq!(a.code, 200);
    rig.until("it stops", |r| {
        r.audio.snapshot().state == PlayState::Stopped
    })
    .await;
    assert_eq!(rig.view().await["receivers"][0]["state"], "waiting");

    let out = heard(&tap);
    let (from, to) = loud_part(&out);
    assert!(to - from > 40_000, "about a second of tone: {}", to - from);
    assert!(longest_hole(&out) < 20, "no holes: {}", longest_hole(&out));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cover_comes_and_goes_with_its_track() {
    let png = include_bytes!("../../core/tests/fixtures/cover.png");
    let cover = Artwork::new(png);
    let rig = rig().await;
    let mut phone = Phone::connect(&rig).await;
    let stream = phone.set_up(ALAC).await;
    phone.record(1).await;
    let at =
        |kind: &str, time: u32| format!("Content-Type: {kind}\r\nRTP-Info: rtptime={time}\r\n");
    let titled = |title: &str| dmap::item(b"mlit", &dmap::item(b"minm", title.as_bytes()));
    let dmap_kind = "application/x-dmap-tagged";
    // Before the music, and before its title.
    let set = "SET_PARAMETER";
    phone.send(set, &at("image/jpeg", 7), png).await;
    phone.send(set, &at(dmap_kind, 7), &titled("One")).await;
    let _playing = stream.play(1, 1000, None, &[]);
    rig.playing_live().await;
    let shows = |title: &'static str, cover: Option<Artwork>| {
        move |r: &Rig| {
            let playing = r.state.receivers.playing(&r.audio.snapshot());
            playing.is_some_and(|(t, c)| t.title.as_deref() == Some(title) && c == cover)
        }
    };
    rig.until("the cover shows", shows("One", cover.clone()))
        .await;

    // The next track's title takes the last one's cover away.
    phone
        .send(set, &at(dmap_kind, 90_000), &titled("Two"))
        .await;
    rig.until("the old cover goes", shows("Two", None)).await;
    phone.send(set, &at("image/png", 90_000), png).await;
    rig.until("the new one comes", shows("Two", cover)).await;
    let a = phone.send(set, &at("image/none", 90_000), b"").await;
    assert_eq!(a.code, 200);
    rig.until("the sender takes it back", shows("Two", None))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_packets_are_sent_again() {
    let rig = rig().await;
    let tap = tap(&rig.audio);
    let mut phone = Phone::connect(&rig).await;
    let stream = phone.set_up(PCM).await;
    phone.record(1).await;
    let _playing = stream.play(1, 0, None, &[30, 31, 32, 60]);
    rig.playing_live().await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    let mut resent = stream.inner.resent.lock().unwrap().clone();
    resent.sort_unstable();
    resent.dedup();
    assert_eq!(resent, [30, 31, 32, 60]);
    let out = heard(&tap);
    assert!(longest_hole(&out) < 20, "no holes: {}", longest_hole(&out));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_on_the_phone_pauses_and_a_seek_plays_no_old_audio() {
    let rig = rig().await;
    let mut phone = Phone::connect(&rig).await;
    let stream = phone.set_up(ALAC).await;
    phone.record(1).await;
    // The first part is held at a level of its own.
    let playing = stream.play(1, 0, Some(0.25), &[]);
    rig.playing_live().await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let a = phone
        .send("FLUSH", "RTP-Info: seq=2000;rtptime=700000\r\n", b"")
        .await;
    assert_eq!(a.code, 200);
    drop(playing);
    rig.until("it pauses", |r| {
        r.audio.snapshot().state == PlayState::Paused
    })
    .await;
    assert_eq!(rig.view().await["receivers"][0]["state"], "active");
    let loads = rig.audio.snapshot().load_seq;

    let tap = tap(&rig.audio);
    let _playing = stream.play(2000, 700_000, Some(-0.5), &[]);
    rig.playing_live().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.audio.snapshot().load_seq, loads, "the same source");
    let out = heard(&tap);
    let (from, to) = loud_part(&out);
    assert!(to > from + 5_000);
    // The renderer's filters may ring a little around the step.
    let highest = out.iter().fold(0f32, |m, x| m.max(*x));
    assert!(highest < 0.05, "old audio came out: {highest}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sender_that_drops_out_carries_on_when_it_is_back() {
    let rig = rig().await;
    let mut phone = Phone::connect(&rig).await;
    let stream = phone.set_up(ALAC).await;
    phone.record(1).await;
    let playing = stream.play(1, 0, None, &[]);
    rig.playing_live().await;
    // Without a word.
    drop(playing);
    rig.until("it pauses", |r| {
        r.audio.snapshot().state == PlayState::Paused
    })
    .await;
    let dry = |r: &Rig| r.audio.snapshot().live.unwrap().stats.underflows;
    let before = dry(&rig);
    let _playing = stream.play(5_000, 0, None, &[]);
    rig.playing_live().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(rig.audio.snapshot().state, PlayState::Playing);
    assert_eq!(dry(&rig), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_volume_mute_and_what_is_saved() {
    let rig = rig().await;
    let mut phone = Phone::connect(&rig).await;
    let stream = phone.set_up(ALAC).await;
    phone.record(1).await;
    assert_eq!(phone.volume("-20").await, 200);
    assert_eq!(
        rig.audio.snapshot().processing.volume_db,
        0.0,
        "not before it plays"
    );
    let _playing = stream.play(1, 0, None, &[]);
    let at = |db: f32| move |r: &Rig| r.audio.snapshot().processing.volume_db == db;
    rig.until("-20 dB", at(-20.0)).await;
    assert_eq!(phone.volume("-144").await, 200);
    rig.until("mute", at(-80.0)).await;
    assert_eq!(phone.volume("-12.5").await, 200);
    rig.until("back", at(-12.5)).await;
    assert_eq!(phone.volume("40").await, 200);
    rig.until("never above full", at(0.0)).await;
    assert_eq!(phone.volume("loud").await, 400);
    assert_eq!(phone.volume("NaN").await, 400);
    let a = phone.send("GET_PARAMETER", "", b"volume\r\n").await;
    assert_eq!(a.body, "volume: 0.000000\r\n");

    assert_eq!(phone.volume("-9").await, 200);
    rig.until("-9 dB", at(-9.0)).await;
    assert_eq!(phone.volume("-144").await, 200);
    rig.until("mute", at(-80.0)).await;
    phone.send("TEARDOWN", "", b"").await;
    rig.until("not left silent", at(-9.0)).await;
    let saved = rig.state.config_view().unwrap().config.processing.volume_db;
    assert_eq!(saved, -9.0);
}

#[tokio::test(flavor = "multi_thread")]
async fn who_wins() {
    let rig = rig().await;
    // Someone at the computer is playing: the phone takes over, once it
    // sends audio and not before.
    rig.play_file().await;
    let mut phone = Phone::connect(&rig).await;
    let stream = phone.set_up(ALAC).await;
    phone.record(1).await;
    assert!(rig.audio.snapshot().file.is_some());
    let playing = stream.play(1, 0, None, &[]);
    rig.playing_live().await;

    // Played on the computer again: the phone is dropped, though it sends.
    rig.play_file().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig.audio.snapshot().file.is_some());
    assert_eq!(rig.view().await["active"], Value::Null);
    // Until it starts again.
    drop(playing);
    phone.send("FLUSH", "RTP-Info: seq=3000\r\n", b"").await;
    let _playing = stream.play(3000, 0, None, &[]);
    rig.playing_live().await;

    // A second phone takes over from the first, whose connection closes.
    let mut second = Phone::connect(&rig).await;
    let stream2 = second.set_up(PCM).await;
    assert!(phone.answer().await.is_none(), "the first is let go");
    second.record(9).await;
    let _playing2 = stream2.play(9, 0, None, &[]);
    rig.playing_live().await;

    // With the other policy a third is refused, and what plays goes on.
    rig.api(
        "POST",
        "/api/v1/receivers",
        Some(json!({ "policy": "keep_playing" })),
    )
    .await;
    rig.play_file().await;
    let mut third = Phone::connect(&rig).await;
    assert_eq!(third.announce(ALAC).await.code, 453);
    assert_eq!(third.send("RECORD", "", b"").await.code, 455);
    assert!(rig.audio.snapshot().file.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn encrypted_audio_and_what_is_not_airplay_are_refused() {
    let rig = rig().await;
    let warning = |v: &Value| {
        v["receivers"][0]["warning"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };

    let mut phone = Phone::connect(&rig).await;
    let sdp = "a=rtpmap:96 AppleLossless\r\na=fmtp:96 352 0 16 40 10 14 2 255 0 0 44100\r\n\
               a=rsaaeskey:AAAA\r\na=aesiv:AAAA\r\n";
    assert_eq!(phone.announce(sdp).await.code, 406);
    let w = warning(&rig.view().await);
    assert!(w.contains("127.0.0.1 could not play: it encrypts"), "{w}");
    assert_eq!(
        phone
            .announce("a=rtpmap:96 mpeg4-generic/44100/2\r\n")
            .await
            .code,
        415
    );
    assert_eq!(phone.announce("").await.code, 400);
    assert_eq!(phone.send("SETUP", "", b"").await.code, 455);
    assert_eq!(phone.send("FLUSH", "", b"").await.code, 455);
    assert_eq!(phone.send("POST", "", b"").await.code, 501);
    let a = phone.send_to("POST", "/feedback", "", b"").await;
    assert_eq!(a.code, 200, "PipeWire checks that we are there this way");

    // A challenge is not answered, and does not stop an unencrypted sender.
    let a = phone
        .send(
            "OPTIONS",
            "Apple-Challenge: AAAAAAAAAAAAAAAAAAAAAA==\r\n",
            b"",
        )
        .await;
    assert_eq!((a.code, a.header("Apple-Response")), (200, None));
    assert_eq!(phone.announce(ALAC).await.code, 200);
    let tcp = "Transport: RTP/AVP/TCP;unicast;interleaved=0-1;mode=record\r\n";
    assert_eq!(phone.send("SETUP", tcp, b"").await.code, 461);

    drop(phone);
    rig.until("the challenge is told", |r| {
        let w = r.receiver.running().unwrap().warning.unwrap_or_default();
        w.contains("asked for proof")
    })
    .await;

    // A web page can only send HTTP.
    let mut web = Phone::connect(&rig).await;
    web.tcp
        .write_all(b"POST / HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    assert!(web.answer().await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn off_stops_the_music_and_the_settings_come_back() {
    let rig = rig().await;
    let mut phone = Phone::connect(&rig).await;
    let stream = phone.set_up(ALAC).await;
    phone.record(1).await;
    let _playing = stream.play(1, 0, None, &[]);
    rig.playing_live().await;
    let (code, v) = rig
        .api(
            "POST",
            "/api/v1/receivers/airplay",
            Some(json!({ "enabled": false })),
        )
        .await;
    assert_eq!((code, &v["state"]), (StatusCode::OK, &json!("off")));
    assert!(phone.answer().await.is_none());
    rig.until("it stops", |r| {
        r.audio.snapshot().state == PlayState::Stopped
    })
    .await;
    assert!(TcpStream::connect(("127.0.0.1", rig.port)).await.is_err());

    rig.api(
        "POST",
        "/api/v1/receivers/airplay",
        Some(json!({ "enabled": true })),
    )
    .await;
    let port = rig.port;
    let id = |s: &AppState| {
        let c = s.config_view().unwrap().config.receivers;
        c.get("airplay").identity.unwrap()
    };
    let identity = id(&rig.state);
    let dir = rig.dir;
    // Free the port, as when the daemon ends.
    rig.receiver.stop().await;
    let mut again = rig_in(dir).await;
    again.state.restore().await;
    again.port = port;
    assert_eq!(again.view().await["receivers"][0]["name"], "Den");
    assert_eq!(id(&again.state), identity);
    let mut phone = Phone::connect(&again).await;
    assert_eq!(phone.send("OPTIONS", "", b"").await.code, 200);
}
