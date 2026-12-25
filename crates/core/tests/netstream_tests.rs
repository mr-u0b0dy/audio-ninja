// SPDX-License-Identifier: Apache-2.0

//! Network streams from in-memory connections: ICY metadata, buffering,
//! reconnects and the end of a stream. (The daemon's tests stream from a
//! real local HTTP server.)

use std::collections::VecDeque;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use audio_ninja::netstream::{
    parse_stream_title, Connection, IcyReader, NetRead, NetState, NetStream, NetStreamOptions,
    StreamConnector,
};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

/// Insert an ICY block with `title` after every `metaint` bytes.
fn with_icy(audio: &[u8], metaint: usize, title: &str) -> Vec<u8> {
    let meta = format!("StreamTitle='{title}';");
    let blocks = meta.len().div_ceil(16);
    let mut block = vec![blocks as u8];
    block.extend_from_slice(meta.as_bytes());
    block.resize(1 + blocks * 16, 0);
    let mut out = Vec::new();
    for (i, chunk) in audio.chunks(metaint).enumerate() {
        out.extend_from_slice(chunk);
        if chunk.len() == metaint {
            // Title only in the first block; empty blocks after it.
            out.extend_from_slice(if i == 0 { &block } else { &[0u8] });
        }
    }
    out
}

struct Reply {
    body: Box<dyn Read + Send>,
    content_type: &'static str,
    metaint: Option<usize>,
    length: Option<u64>,
}

fn reply(body: Vec<u8>, content_type: &'static str, live: bool) -> Reply {
    let length = (!live).then_some(body.len() as u64);
    Reply {
        body: Box::new(Cursor::new(body)),
        content_type,
        metaint: None,
        length,
    }
}

struct MemConnector {
    replies: VecDeque<Reply>,
    connects: Arc<std::sync::atomic::AtomicUsize>,
}

impl StreamConnector for MemConnector {
    fn connect(&mut self, _stop: &Arc<AtomicBool>) -> Result<Connection, String> {
        self.connects
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let r = self.replies.pop_front().ok_or("connection refused")?;
        Ok(Connection {
            reader: r.body,
            content_type: Some(r.content_type.into()),
            icy_metaint: r.metaint,
            icy_name: Some("Test Radio".into()),
            length: r.length,
        })
    }
}

fn connector(replies: Vec<Reply>) -> Box<MemConnector> {
    Box::new(MemConnector {
        replies: replies.into(),
        connects: Default::default(),
    })
}

fn fast(buffer_ms: u32, max_retries: u32) -> NetStreamOptions {
    NetStreamOptions {
        buffer_ms,
        max_retries,
        first_retry: Duration::from_millis(10),
        max_retry_delay: Duration::from_millis(20),
        open_timeout: Duration::from_secs(5),
        ..Default::default()
    }
}

/// Read until the end; frames read. Fails after `limit`.
fn drain(s: &mut NetStream, limit: Duration) -> usize {
    let give_up = Instant::now() + limit;
    let mut frames = 0;
    loop {
        match s.read_block(1024) {
            NetRead::Block(b) => frames += b.frame_len(),
            NetRead::Wait => std::thread::sleep(Duration::from_millis(2)),
            NetRead::End => return frames,
        }
        assert!(Instant::now() < give_up, "stream did not end");
    }
}

#[test]
fn stream_title_parsing() {
    assert_eq!(
        parse_stream_title(b"StreamTitle='Artist - Song';\0\0\0").as_deref(),
        Some("Artist - Song")
    );
    assert_eq!(
        parse_stream_title(b"StreamTitle='Don't Stop';StreamUrl='http://x';").as_deref(),
        Some("Don't Stop")
    );
    // Latin-1 from older servers.
    assert_eq!(
        parse_stream_title(b"StreamTitle='Caf\xe9';").as_deref(),
        Some("Café")
    );
    assert_eq!(parse_stream_title(b"StreamUrl='x';"), None);
}

#[test]
fn icy_reader_strips_metadata() {
    let audio: Vec<u8> = (0..100u8).collect();
    let stream = with_icy(&audio, 16, "Hello");
    let (tx, rx) = mpsc::channel();
    let mut r = IcyReader::new(Cursor::new(stream), 16, move |t| {
        let _ = tx.send(t);
    });
    let mut out = Vec::new();
    r.read_to_end(&mut out).unwrap();
    assert_eq!(out, audio);
    assert_eq!(rx.try_recv().unwrap().as_deref(), Some("Hello"));
}

#[test]
fn finite_stream_plays_to_its_end() {
    let mut s = NetStream::open(
        "http://test/tone.mp3",
        connector(vec![reply(fixture("tone.mp3"), "audio/mpeg", false)]),
        fast(200, 3),
    )
    .unwrap();
    assert_eq!(s.info().sample_rate, 44_100);
    assert_eq!(s.info().total_frames, None);
    let frames = drain(&mut s, Duration::from_secs(5));
    assert!((20_000..30_000).contains(&frames), "{frames} frames");
    let st = s.status();
    assert_eq!(st.state, NetState::Ended);
    assert_eq!(st.reconnects, 0);
    assert_eq!(st.station.as_deref(), Some("Test Radio"));
}

/// Fails with an error (not a clean end) after `left` bytes.
struct Broken {
    inner: Cursor<Vec<u8>>,
    left: usize,
}

impl Read for Broken {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other("connection reset"));
        }
        let want = buf.len().min(self.left);
        let n = self.inner.read(&mut buf[..want])?;
        self.left -= n;
        Ok(n)
    }
}

/// A track sent without a length (a phone transcoding on the fly) ends at
/// its end instead of being connected again.
#[test]
fn finite_option_ends_a_stream_without_a_length() {
    let conn = connector(vec![
        reply(fixture("tone.mp3"), "audio/mpeg", true),
        reply(fixture("tone.mp3"), "audio/mpeg", true),
    ]);
    let connects = conn.connects.clone();
    let opts = NetStreamOptions {
        finite: true,
        ..fast(200, 3)
    };
    let mut s = NetStream::open("http://phone/track", conn, opts).unwrap();
    let frames = drain(&mut s, Duration::from_secs(5));
    assert!((20_000..30_000).contains(&frames), "{frames} frames");
    assert_eq!(connects.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(s.status().state, NetState::Ended);
}

/// A dropped connection in the middle of a track goes on from there: the
/// track is neither cut short nor played twice.
#[test]
fn finite_stream_carries_on_after_a_drop() {
    let whole = {
        let conn = connector(vec![reply(fixture("tone.mp3"), "audio/mpeg", false)]);
        let mut s = NetStream::open("http://phone/track", conn, fast(200, 3)).unwrap();
        drain(&mut s, Duration::from_secs(5))
    };
    let mp3 = fixture("tone.mp3");
    let half = mp3.len() / 2;
    let mut cut = reply(mp3.clone(), "audio/mpeg", false);
    cut.body = Box::new(Broken {
        inner: Cursor::new(mp3.clone()),
        left: half,
    });
    let conn = connector(vec![cut, reply(mp3, "audio/mpeg", false)]);
    let connects = conn.connects.clone();
    let opts = NetStreamOptions {
        finite: true,
        ..fast(200, 3)
    };
    let mut s = NetStream::open("http://phone/track", conn, opts).unwrap();
    let frames = drain(&mut s, Duration::from_secs(5));
    assert_eq!(connects.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(frames, whole);
}

#[test]
fn start_ms_skips_the_beginning() {
    let read = |start_ms| {
        let conn = connector(vec![reply(fixture("tone.mp3"), "audio/mpeg", false)]);
        let opts = NetStreamOptions {
            start_ms,
            ..fast(200, 3)
        };
        let mut s = NetStream::open("http://phone/track", conn, opts).unwrap();
        drain(&mut s, Duration::from_secs(5))
    };
    // 200 ms at 44.1 kHz.
    assert_eq!(read(0) - read(200), 8_820);
    // Past the end: nothing is left to play, and it ends.
    assert_eq!(read(60_000), 0);
}

#[test]
fn live_stream_reconnects_and_reads_icy_titles() {
    let mp3 = fixture("tone.mp3");
    let mut first = reply(with_icy(&mp3, 1000, "Artist - Song"), "audio/mpeg", true);
    first.metaint = Some(1000);
    let mut second = reply(with_icy(&mp3, 1000, "Next Song"), "audio/mpeg", true);
    second.metaint = Some(1000);
    let conn = connector(vec![first, second]);
    let connects = conn.connects.clone();

    // A live stream that drops is connected again; once the retries are
    // used up it ends.
    let mut s = NetStream::open("http://test/live", conn, fast(200, 1)).unwrap();
    let frames = drain(&mut s, Duration::from_secs(10));
    // Two connections' worth of audio, with the metadata taken out (an ICY
    // block left in would be decoded as garbage or lost frames).
    assert!((45_000..60_000).contains(&frames), "{frames} frames");
    let st = s.status();
    assert!(connects.load(std::sync::atomic::Ordering::SeqCst) >= 3);
    assert_eq!(st.reconnects, 2, "{st:?}");
    assert_eq!(st.title.as_deref(), Some("Next Song"));
    assert_eq!(st.state, NetState::Failed);
    assert!(st.last_error.is_some());
}

#[test]
fn reconnect_at_another_rate_keeps_the_first_format() {
    let conn = connector(vec![
        reply(fixture("tone.mp3"), "audio/mpeg", true),
        reply(fixture("tone.opus"), "audio/ogg", true),
    ]);
    let mut s = NetStream::open("http://test/live", conn, fast(200, 1)).unwrap();
    assert_eq!(s.info().sample_rate, 44_100);
    let frames = drain(&mut s, Duration::from_secs(10));
    // 0.5 s at 44.1 kHz plus the Opus half second resampled to 44.1 kHz.
    assert!((40_000..60_000).contains(&frames), "{frames} frames");
}

#[test]
fn open_fails_when_nothing_answers() {
    let started = Instant::now();
    let r = NetStream::open("http://test/none", connector(vec![]), fast(200, 2));
    assert!(r.is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn open_fails_for_something_that_is_not_audio() {
    let r = NetStream::open(
        "http://test/page",
        connector(vec![reply(
            b"<html>hello</html>".to_vec(),
            "text/html",
            false,
        )]),
        fast(200, 0),
    );
    assert!(r.is_err());
}

/// Hands out bytes as the test sends them; EOF when the sender is dropped.
struct ChannelReader {
    rx: mpsc::Receiver<Vec<u8>>,
    pending: Cursor<Vec<u8>>,
}

impl Read for ChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let n = self.pending.read(buf)?;
            if n > 0 {
                return Ok(n);
            }
            match self.rx.recv() {
                Ok(data) => self.pending = Cursor::new(data),
                Err(_) => return Ok(0),
            }
        }
    }
}

#[test]
fn waits_for_the_buffer_before_playing() {
    let (tx, rx) = mpsc::channel();
    tx.send(fixture("tone.mp3")).unwrap();
    let body = ChannelReader {
        rx,
        pending: Cursor::new(Vec::new()),
    };
    let conn = connector(vec![Reply {
        body: Box::new(body),
        content_type: "audio/mpeg",
        metaint: None,
        length: None,
    }]);
    // 5 s of buffer; the connection has only sent half a second.
    let mut s = NetStream::open("http://test/live", conn, fast(5_000, 0)).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(!s.ready());
    assert!(matches!(s.read_block(1024), NetRead::Wait));
    let st = s.status();
    assert_eq!(st.state, NetState::Buffering);
    assert!(st.buffered_ms > 300, "{st:?}");

    // The connection ends and there are no retries: what is buffered plays.
    drop(tx);
    let frames = drain(&mut s, Duration::from_secs(5));
    assert!(frames > 20_000, "{frames}");
}
