// SPDX-License-Identifier: Apache-2.0

//! A Snapcast client: plays what a Snapcast server sends, in step with the
//! server's other clients.
//!
//! The other side of [`crate::sink::snapcast`], and written like it from
//! the Snapcast binary protocol document (`doc/binary_protocol.md` in the
//! Snapcast repository) and by trying it against a server; no Snapcast code
//! is used. The client connects, says who it is (`Hello`) and asks for the
//! server's time again and again. The server sends its settings, a codec
//! header, then chunks: each is heard its timestamp plus `bufferMs` minus
//! this client's `latency` later, on the server's clock.
//!
//! PCM, FLAC and Opus streams play. Ogg Vorbis, which a server can be set
//! to as well, is refused.

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tracing::debug;

use super::synced::chunks::{self, Codec, PcmLayout, StreamFormat};
use super::synced::schedule::Schedule;
use super::synced::{Command, Event, Volume};
use crate::clock::{Clock, ClockEstimator, SyncSample};
use crate::sink::snapcast::proto::{self, Base, Hello};

pub use crate::sink::snapcast::DEFAULT_PORT;

/// The mDNS service type servers announce.
pub const SERVICE_TYPE: &str = "_snapcast._tcp.local.";
/// Encoded audio kept, bytes: several seconds of any format.
const MAX_QUEUED: usize = 16 << 20;
/// The longest buffer or latency a server may ask for, ms.
const MAX_DELAY_MS: i64 = 60_000;
/// The clock is asked for this often until it is known well, then once a
/// second.
const FAST_TIME: Duration = Duration::from_millis(50);
const FAST_REQUESTS: u32 = 20;
const SLOW_TIME: Duration = Duration::from_secs(1);
/// Time requests kept until they are answered.
const MAX_PENDING: usize = 32;
/// A server answers every time request, so one silent this long is gone.
const SILENT_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(10);

/// What the server is told about this client. `id` is what it knows the
/// client by, and `name` what it shows.
pub fn hello(id: &str, name: &str) -> Hello {
    Hello {
        id: id.to_string(),
        mac: "00:00:00:00:00:00".into(),
        host_name: name.to_string(),
        client_name: "Audio Ninja".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        instance: 1,
        protocol_version: 2,
    }
}

/// The Server Settings message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    buffer_ms: i64,
    latency: i64,
    volume: u8,
    muted: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            buffer_ms: 1000,
            latency: 0,
            volume: 100,
            muted: false,
        }
    }
}

impl Settings {
    fn volume(&self) -> Volume {
        Volume {
            percent: self.volume.min(100),
            muted: self.muted,
        }
    }

    /// From a chunk's timestamp to when it is heard, ns.
    fn delay_ns(&self) -> i64 {
        let ms = |v: i64| v.clamp(-MAX_DELAY_MS, MAX_DELAY_MS);
        (ms(self.buffer_ms) - ms(self.latency)) * 1_000_000
    }
}

/// What a Codec Header message says is coming.
pub fn parse_format(payload: &[u8]) -> Result<StreamFormat, String> {
    let (codec, header) = proto::parse_codec_header(payload).ok_or("a broken codec header")?;
    let u16_at = |i: usize| {
        header
            .get(i..i + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |i: usize| {
        header
            .get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (codec, rate, channels) = match codec {
        "pcm" => {
            let fields = (header.get(..4), u16_at(22), u32_at(24), u16_at(34));
            let (Some(b"RIFF"), Some(channels), Some(rate), Some(bits)) = fields else {
                return Err("a broken PCM header".into());
            };
            let layout = match bits {
                16 => PcmLayout::I16,
                24 => PcmLayout::I24In32,
                32 => PcmLayout::I32,
                _ => return Err(format!("{bits}-bit PCM")),
            };
            (Codec::Pcm(layout), rate, channels.into())
        }
        "flac" => {
            let info = chunks::flac_header(header).ok_or("a broken FLAC header")?;
            (Codec::Flac(info.header), info.rate, info.channels)
        }
        "opus" => {
            let (Some(proto::OPUS_ID), Some(rate), Some(channels)) =
                (u32_at(0), u32_at(4), u16_at(10))
            else {
                return Err("a broken Opus header".into());
            };
            (Codec::Opus, rate, channels.into())
        }
        other => {
            let name: String = other
                .chars()
                .filter(|c| c.is_ascii_graphic())
                .take(16)
                .collect();
            return Err(format!("the codec {name:?}"));
        }
    };
    StreamFormat {
        codec,
        rate,
        channels,
    }
    .check()
}

/// The next whole message at the start of `buf`, and its length.
fn parse_message(buf: &[u8]) -> io::Result<Option<(Base, &[u8], usize)>> {
    let Some(head) = buf.first_chunk::<{ proto::BASE_LEN }>() else {
        return Ok(None);
    };
    let base = Base::decode(head);
    if base.size > proto::MAX_PAYLOAD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("message of {} bytes is too large", base.size),
        ));
    }
    let end = proto::BASE_LEN + base.size as usize;
    Ok(buf
        .get(proto::BASE_LEN..end)
        .map(|payload| (base, payload, end)))
}

/// The protocol's state on one connection, apart from its socket.
struct Session {
    clock: Arc<dyn Clock>,
    estimator: ClockEstimator,
    /// (message id, our time) of time requests under way.
    pending: VecDeque<(u16, i64)>,
    next_id: u16,
    settings: Option<Settings>,
    /// The volume as the server knows it.
    volume: Volume,
    format: Option<Arc<StreamFormat>>,
    schedule: Schedule,
}

impl Session {
    fn new(clock: Arc<dyn Clock>, volume: Volume) -> Self {
        Self {
            clock,
            estimator: ClockEstimator::default(),
            pending: VecDeque::new(),
            next_id: 1,
            settings: None,
            volume,
            format: None,
            schedule: Schedule::new(MAX_QUEUED),
        }
    }

    fn time_request(&mut self) -> Vec<u8> {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        // As the wire has it: whole microseconds.
        let now = self.clock.now_ns() / 1000 * 1000;
        if self.pending.len() == MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back((id, now));
        let base = Base {
            kind: proto::TIME,
            id,
            sent_ns: now,
            ..Base::default()
        };
        proto::message_with(base, &proto::time_payload(0))
    }

    fn client_info(&self) -> Vec<u8> {
        let json = serde_json::json!({
            "volume": self.volume.percent,
            "muted": self.volume.muted,
        });
        let payload = proto::string_payload(&json.to_string());
        let base = Base {
            kind: proto::CLIENT_INFO,
            sent_ns: self.clock.now_ns(),
            ..Base::default()
        };
        proto::message_with(base, &payload)
    }

    /// Take in a message that arrived at `now`. Returns what to send back.
    fn on_message(
        &mut self,
        base: &Base,
        payload: &[u8],
        now: i64,
        out: &mut Vec<Event>,
    ) -> Result<Option<Vec<u8>>, String> {
        match base.kind {
            proto::TIME => {
                let asked = self
                    .pending
                    .iter()
                    .position(|(id, _)| *id == base.refers_to);
                if let (Some(i), Some(there)) = (asked, proto::parse_time(payload)) {
                    let t1 = self.pending[i].1;
                    self.pending.drain(..=i);
                    self.estimator.add(SyncSample {
                        t1,
                        t2: t1.saturating_add(there),
                        t3: base.sent_ns,
                        t4: now,
                    });
                }
            }
            proto::SERVER_SETTINGS => {
                let settings: Settings = proto::read_string(payload)
                    .and_then(|s| serde_json::from_str(s).ok())
                    .ok_or("broken settings from the server")?;
                let first = self.settings.replace(settings).is_none();
                if first {
                    // A new client starts at full volume. This one is
                    // already set to something: say so instead.
                    return Ok(Some(self.client_info()));
                }
                if settings.volume() != self.volume {
                    self.volume = settings.volume();
                    out.push(Event::Volume(self.volume));
                }
            }
            proto::CODEC_HEADER => {
                self.schedule.clear(out);
                self.format = None;
                let format = parse_format(payload)
                    .map_err(|e| format!("the server sends what cannot be played: {e}"))?;
                self.format = Some(Arc::new(format));
            }
            proto::WIRE_CHUNK => {
                if let (Some(format), Some((at, data))) =
                    (&self.format, proto::parse_wire_chunk(payload))
                {
                    if !self.schedule.push(at, data.to_vec(), format) {
                        debug!("Snapcast: no room for a chunk");
                    }
                }
            }
            proto::ERROR => {
                // A code, then two strings: what is wrong, and more about it.
                let text = payload
                    .get(4..)
                    .and_then(proto::read_string)
                    .unwrap_or("no reason given");
                let text: String = text.chars().filter(|c| !c.is_control()).take(120).collect();
                return Err(format!("the server refused: {text}"));
            }
            _ => {}
        }
        Ok(None)
    }

    fn play_due(&mut self, out: &mut Vec<Event>) {
        let Some(delay) = self.settings.map(|s| s.delay_ns()) else {
            return;
        };
        let estimator = &self.estimator;
        self.schedule.play_due(
            self.clock.now_ns(),
            |at| estimator.to_local(at.saturating_add(delay)),
            out,
        );
    }
}

/// Play from the server at the other end of `stream`, until `commands`
/// closes (then it is `Ok`) or the connection ends. `volume` is what it is
/// set to now.
pub async fn run(
    mut stream: TcpStream,
    hello: &Hello,
    clock: Arc<dyn Clock>,
    volume: Volume,
    events: &mpsc::Sender<Event>,
    commands: &mut mpsc::Receiver<Command>,
) -> Result<(), String> {
    let _ = stream.set_nodelay(true);
    let (mut rd, mut wr) = stream.split();
    let mut session = Session::new(clock, volume);
    let json = serde_json::to_string(hello).map_err(|e| e.to_string())?;
    let mut to_send = proto::message(proto::HELLO, 0, &proto::string_payload(&json));
    proto::stamp_sent(&mut to_send, session.clock.now_ns());

    let mut buf = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    let mut out = Vec::new();
    let mut heard = Instant::now();
    let mut asked = 0;
    let mut ask = tokio::time::interval(FAST_TIME);
    ask.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        if !to_send.is_empty() {
            tokio::time::timeout(WRITE_TIMEOUT, wr.write_all(&to_send))
                .await
                .map_err(|_| "the server does not answer".to_string())?
                .map_err(|e| e.to_string())?;
            to_send.clear();
        }
        for e in out.drain(..) {
            if events.send(e).await.is_err() {
                return Ok(());
            }
        }
        tokio::select! {
            r = rd.read(&mut chunk) => {
                let now = session.clock.now_ns();
                let n = r.map_err(|e| e.to_string())?;
                if n == 0 {
                    return Err("the server closed the connection".into());
                }
                heard = Instant::now();
                buf.extend_from_slice(&chunk[..n]);
                let mut used = 0;
                while let Some((base, payload, len)) =
                    parse_message(&buf[used..]).map_err(|e| e.to_string())?
                {
                    let answer = session.on_message(&base, payload, now, &mut out)?;
                    to_send.extend(answer.into_iter().flatten());
                    used += len;
                }
                buf.drain(..used);
            }
            _ = ask.tick() => {
                if heard.elapsed() > SILENT_TIMEOUT {
                    return Err("the server does not answer".into());
                }
                to_send.extend(session.time_request());
                asked += 1;
                if asked == FAST_REQUESTS {
                    ask = tokio::time::interval_at(Instant::now() + SLOW_TIME, SLOW_TIME);
                }
            }
            _ = tick.tick() => session.play_due(&mut out),
            c = commands.recv() => match c {
                None => return Ok(()),
                Some(Command::Volume(v)) => {
                    session.volume = v;
                    if session.settings.is_some() {
                        to_send.extend(session.client_info());
                    }
                }
                // The protocol has no word for it.
                Some(Command::Leave) => {}
            }
        }
    }
}

/// The first server announced over mDNS that `usable` accepts. Waits until
/// there is one.
pub async fn find_server(usable: impl Fn(SocketAddr) -> bool) -> Result<SocketAddr, String> {
    /// Ends the search when dropped.
    struct Search(mdns_sd::ServiceDaemon);
    impl Drop for Search {
        fn drop(&mut self) {
            let _ = self.0.shutdown();
        }
    }
    let search = Search(mdns_sd::ServiceDaemon::new().map_err(|e| e.to_string())?);
    let found = search.0.browse(SERVICE_TYPE).map_err(|e| e.to_string())?;
    loop {
        let event = found.recv_async().await.map_err(|e| e.to_string())?;
        if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
            let mut addresses: Vec<SocketAddr> = info
                .get_addresses()
                .iter()
                .map(|ip| SocketAddr::new(ip.to_ip_addr(), info.get_port()))
                .filter(|a| usable(*a))
                .collect();
            addresses.sort_by_key(|a| (!a.is_ipv4(), *a));
            if let Some(a) = addresses.first() {
                return Ok(*a);
            }
        }
    }
}

/// Everything a server can send, for the fuzz tests: `bytes` as they come
/// from the socket.
#[doc(hidden)]
pub fn fuzz(bytes: &[u8]) {
    let clock = Arc::new(crate::clock::ManualClock::new(1_000_000_000));
    let volume = Volume {
        percent: 50,
        muted: false,
    };
    let mut session = Session::new(clock.clone(), volume);
    session.time_request();
    let (mut rest, mut out) = (bytes, Vec::new());
    while let Ok(Some((base, payload, len))) = parse_message(rest) {
        if session
            .on_message(&base, payload, clock.now_ns(), &mut out)
            .is_err()
        {
            break;
        }
        rest = &rest[len..];
        clock.advance(100_000_000);
        session.play_due(&mut out);
        out.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    const MS: i64 = 1_000_000;
    const LOUD: Volume = Volume {
        percent: 40,
        muted: false,
    };

    fn message(kind: u16, refers_to: u16, sent_ns: i64) -> Base {
        Base {
            kind,
            refers_to,
            sent_ns,
            ..Base::default()
        }
    }

    #[test]
    fn test_formats() {
        let f = |p: Vec<u8>| parse_format(&p);
        assert_eq!(
            f(proto::pcm_codec_header(44_100, 24, 2)),
            Ok(StreamFormat {
                codec: Codec::Pcm(PcmLayout::I24In32),
                rate: 44_100,
                channels: 2
            })
        );
        assert_eq!(
            f(proto::opus_codec_header(48_000, 16, 2)).unwrap().codec,
            Codec::Opus
        );
        let flac = crate::flac::stream_header(96_000, 6, 24, 16, 4096);
        let flac = f(proto::codec_header("flac", &flac)).unwrap();
        assert_eq!((flac.rate, flac.channels), (96_000, 6));
        assert_eq!(
            f(proto::codec_header("ogg", b"OggS")),
            Err("the codec \"ogg\"".into())
        );
        assert!(f(proto::pcm_codec_header(48_000, 8, 2)).is_err());
        assert!(f(proto::codec_header("pcm", b"RIFF")).is_err());
        assert!(f(vec![1, 2]).is_err());
    }

    /// The server's clock is an hour ahead; messages take 3 ms each way.
    #[test]
    fn test_plays_by_the_servers_clock() {
        const AHEAD: i64 = 3_600_000 * MS;
        let clock = Arc::new(ManualClock::new(10_000 * MS));
        let mut s = Session::new(clock.clone(), LOUD);
        let mut out = Vec::new();
        for _ in 0..4 {
            let asked = Base::decode(s.time_request().first_chunk().unwrap());
            clock.advance(3 * MS);
            let there = clock.now_ns() + AHEAD;
            let latency = proto::time_payload(there - asked.sent_ns);
            clock.advance(3 * MS);
            let base = message(proto::TIME, asked.id, there);
            s.on_message(&base, &latency, clock.now_ns(), &mut out)
                .unwrap();
        }
        let settings = proto::server_settings(1000, 100, 100, false);
        let base = message(proto::SERVER_SETTINGS, 0, 0);
        s.on_message(&base, &settings, 0, &mut out).unwrap();
        let header = proto::pcm_codec_header(48_000, 16, 1);
        let base = message(proto::CODEC_HEADER, 0, 0);
        s.on_message(&base, &header, 0, &mut out).unwrap();
        // Recorded now, so heard 900 ms from now.
        let recorded = clock.now_ns();
        let chunk = proto::wire_chunk_message(recorded + AHEAD, &[0; 1920]);
        let base = message(proto::WIRE_CHUNK, 0, 0);
        s.on_message(&base, &chunk[proto::BASE_LEN..], 0, &mut out)
            .unwrap();
        assert_eq!(out, []);

        let due = recorded + 900 * MS - super::super::synced::schedule::LEAD_NS;
        clock.set(due - MS);
        s.play_due(&mut out);
        assert_eq!(out, []);
        clock.set(due + MS);
        s.play_due(&mut out);
        assert!(matches!(out[..], [Event::Start { .. }, Event::Frames(_)]));
    }

    #[test]
    fn test_keeps_its_own_volume_until_the_server_changes_it() {
        let mut s = Session::new(Arc::new(ManualClock::new(0)), LOUD);
        let mut out = Vec::new();
        let mut settings = |s: &mut Session, volume, muted| {
            let p = proto::server_settings(1000, 0, volume, muted);
            let base = message(proto::SERVER_SETTINGS, 0, 0);
            let answer = s.on_message(&base, &p, 0, &mut out).unwrap();
            (answer, std::mem::take(&mut out))
        };
        // The server's first word is its default.
        let (answer, events) = settings(&mut s, 100, false);
        assert_eq!(events, []);
        let answer = answer.unwrap();
        assert_eq!(answer[0], proto::CLIENT_INFO as u8);
        let told = proto::read_string(&answer[proto::BASE_LEN..]).unwrap();
        assert_eq!(told, r#"{"muted":false,"volume":40}"#);
        // Something else changed.
        assert_eq!(settings(&mut s, 40, false), (None, vec![]));
        let quiet = Volume {
            percent: 40,
            muted: true,
        };
        assert_eq!(
            settings(&mut s, 40, true),
            (None, vec![Event::Volume(quiet)])
        );
    }

    #[test]
    fn test_messages_in_pieces() {
        let m = proto::message(proto::TIME, 7, &proto::time_payload(5));
        assert!(parse_message(&m[..m.len() - 1]).unwrap().is_none());
        assert!(parse_message(&m[..3]).unwrap().is_none());
        let (base, payload, len) = parse_message(&m).unwrap().unwrap();
        assert_eq!((base.refers_to, payload.len(), len), (7, 8, m.len()));
        let mut huge = m;
        huge[22..26].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_message(&huge).is_err());
    }

    #[test]
    fn test_a_refusal_is_told() {
        let mut s = Session::new(Arc::new(ManualClock::new(0)), LOUD);
        let mut p = 401u32.to_le_bytes().to_vec();
        p.extend(proto::string_payload("Unauthorized\n"));
        let e = s.on_message(&message(proto::ERROR, 0, 0), &p, 0, &mut Vec::new());
        assert_eq!(e, Err("the server refused: Unauthorized".into()));
    }
}
