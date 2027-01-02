// SPDX-License-Identifier: Apache-2.0

//! The play queue from one item to the next without a pause: a recording cut
//! into pieces comes out of a sink as it was in one piece.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use audio_ninja_daemon::audio_engine::{AudioEngineHandle, EngineSnapshot, OutputTap, PlayState};
use audio_ninja_daemon::events::Topic;
use audio_ninja_daemon::queue::{self, QueueItem, Repeat};
use audio_ninja_daemon::{now_playing, AppState, OutputKind};
use axum::extract::{Path as UrlPath, State};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A fifth of a second in, and not at the edge of a block.
const PIECE: usize = 31_007;

fn music(frame: usize) -> f32 {
    let t = frame as f32 / 48_000.0;
    0.3 * (std::f32::consts::TAU * 311.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 57.3 * t).cos()
}

fn write(path: &Path, frames: std::ops::Range<usize>) {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for frame in frames {
        w.write_sample(music(frame)).unwrap();
        w.write_sample(-music(frame)).unwrap();
    }
    w.finalize().unwrap();
}

struct Rig {
    dir: tempfile::TempDir,
    state: AppState,
    audio: AudioEngineHandle,
    tap: OutputTap,
}

async fn rig() -> Rig {
    let state = AppState::new(OutputKind::Null);
    let audio = state.engine.read().await.audio();
    let tap = OutputTap::default();
    audio.set_tap(Some(tap.clone()));
    Rig {
        dir: tempfile::tempdir().unwrap(),
        state,
        audio,
        tap,
    }
}

impl Rig {
    /// Piece `n` of the recording as a file.
    fn piece(&self, n: usize) -> PathBuf {
        let path = self.dir.path().join(format!("{n}.wav"));
        write(&path, n * PIECE..(n + 1) * PIECE);
        path
    }

    async fn add(&self, file: &Path) -> String {
        let file = file.to_str().unwrap().to_string();
        let title = file.rsplit(['/', '\\']).next().unwrap().to_string();
        self.add_item(QueueItem::new(Some(file), None, Some(title)).unwrap())
            .await
    }

    async fn add_item(&self, item: QueueItem) -> String {
        let added = queue::add_all(&self.state, vec![item], None).await.unwrap();
        added[0].id.clone()
    }

    async fn remove(&self, id: &str) {
        let id = UrlPath(id.to_string());
        let _ = queue::remove(State(self.state.clone()), id).await.unwrap();
    }

    /// Look at the engine until `done`, and never see it stop before.
    async fn until(&self, done: impl Fn(&EngineSnapshot) -> bool) -> EngineSnapshot {
        let give_up = Instant::now() + Duration::from_secs(15);
        loop {
            let snap = self.audio.snapshot();
            if done(&snap) {
                return snap;
            }
            assert!(Instant::now() < give_up, "never happened: {snap:?}");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    /// The next item is decoded, and the one before it is still heard.
    async fn until_queued(&self, loads: u64) {
        self.until(|s| s.load_seq == loads && s.next.is_some() && s.remaining.is_none())
            .await;
    }

    async fn until_ended(&self, ends: u64) -> EngineSnapshot {
        self.until(|s| s.track_ends == ends && s.state == PlayState::Stopped)
            .await
    }

    /// The left channel of everything that was played.
    fn heard(&self) -> Vec<f32> {
        self.tap.lock().unwrap().sinks[0].1[0].clone()
    }
}

fn recording(frames: std::ops::Range<usize>) -> Vec<f32> {
    frames.map(music).collect()
}

/// `heard` is `want`, apart from rounding.
fn assert_same(heard: &[f32], want: &[f32]) {
    assert_eq!(heard.len(), want.len());
    let off = heard
        .iter()
        .zip(want)
        .position(|(a, b)| (a - b).abs() > 1e-6);
    assert_eq!(off, None, "the first frame that is not as recorded");
}

/// An HTTP server with one file.
async fn serve(body: Vec<u8>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/song.wav", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = socket.read(&mut [0; 4096]).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&body).await;
        }
    });
    url
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_recording_in_pieces_plays_as_one() {
    let r = rig().await;
    r.add(&r.piece(0)).await;
    // Something that is gone is left out.
    r.add(&r.dir.path().join("gone.wav")).await;
    r.add(&r.piece(1)).await;
    let url = serve(std::fs::read(r.piece(2)).unwrap()).await;
    r.add_item(QueueItem::new(None, Some(url), Some("From the web".into())).unwrap())
        .await;
    r.add(&r.piece(3)).await;

    queue::play_index(&r.state, 0).await.unwrap();
    let mut titles = Vec::new();
    let mut position = (0, 0);
    loop {
        let snap = r.audio.snapshot();
        if snap.state == PlayState::Stopped {
            break;
        }
        assert!((snap.load_seq, snap.position) >= position, "went back");
        position = (snap.load_seq, snap.position);
        let title = now_playing::now_playing(&r.state, &snap).0.title.unwrap();
        if titles.last() != Some(&title) {
            titles.push(title);
        }
        tokio::time::sleep(Duration::from_millis(3)).await;
    }
    let snap = r.until_ended(1).await;
    assert_eq!(titles, ["0.wav", "1.wav", "From the web", "3.wav"]);
    assert_eq!((snap.load_seq, snap.underruns), (4, 0));
    assert_eq!(r.state.queue.view().current_index, Some(4));
    assert_same(&r.heard(), &recording(0..4 * PIECE));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeating_has_no_pause_either() {
    // One item, around and around.
    let r = rig().await;
    r.add(&r.piece(0)).await;
    r.add(&r.piece(1)).await;
    queue::set_mode(&r.state, None, Some(Repeat::One)).await;
    let mut events = r.state.events.subscribe(&r.state);
    queue::play_index(&r.state, 0).await.unwrap();
    r.until(|s| s.load_seq == 3).await;
    // A phone's lock screen learns of each start: one that is only told of
    // changes would stay at the song's end.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut starts = 0;
    while let Ok(event) = events.try_recv() {
        let playing = event.json.contains(r#""transport_state":"Playing""#);
        starts += usize::from(event.topic == Topic::Transport && playing);
    }
    assert_eq!(starts, 3);
    assert_eq!(r.state.queue.view().current_index, Some(0));
    // Then all of them: from the second back to the first.
    queue::set_mode(&r.state, None, Some(Repeat::All)).await;
    r.until(|s| s.load_seq == 5).await;
    queue::set_mode(&r.state, None, Some(Repeat::Off)).await;
    r.until_ended(1).await;
    let (a, b) = (recording(0..PIECE), recording(PIECE..2 * PIECE));
    assert_same(
        &r.heard(),
        &[&a, &a, &a, &b, &a, &b].map(|p| &p[..]).concat(),
    );

    // Mixed, every round has each once, and no round ends with a pause.
    let r = rig().await;
    for n in 0..3 {
        r.add(&r.piece(n)).await;
    }
    queue::set_mode(&r.state, Some(true), Some(Repeat::All)).await;
    queue::play_index(&r.state, 0).await.unwrap();
    let mut played = Vec::new();
    for load in 1..=6 {
        let snap = r.until(|s| s.load_seq == load).await;
        assert_eq!((snap.track_ends, snap.state), (0, PlayState::Playing));
        played.push(snap.file.unwrap());
    }
    for round in played.chunks(3) {
        let different: std::collections::HashSet<_> = round.iter().collect();
        assert_eq!(different.len(), 3, "{round:?}");
    }
}

/// The queue is as it is when the song ends, not as it was when the next one
/// was opened.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_shortly_before_the_end_counts() {
    let r = rig().await;
    r.add(&r.piece(0)).await;
    let one = r.add(&r.piece(1)).await;
    let two = r.add(&r.piece(2)).await;
    queue::play_index(&r.state, 0).await.unwrap();
    // Opened already, and then another one is next.
    r.until(|s| s.next.as_ref() == Some(&one)).await;
    assert!(r.state.queue.move_item(&two, 1));
    r.until(|s| s.next.as_ref() == Some(&two)).await;
    let snap = r.until(|s| s.load_seq == 2).await;
    assert_eq!(snap.file, Some(r.dir.path().join("2.wav")));

    // Removed while its first frames wait to be played: the one after it
    // begins anew.
    r.add(&r.piece(3)).await;
    r.until_queued(2).await;
    r.remove(&one).await;
    let third = Some(r.dir.path().join("3.wav"));
    r.until(|s| s.file == third && s.state == PlayState::Playing)
        .await;
    let view = r.state.queue.view();
    assert_eq!((view.current_index, view.items.len()), (Some(2), 3));
    r.until_ended(1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queue_that_is_cleared_ends_with_the_song() {
    let r = rig().await;
    for n in 0..2 {
        r.add(&r.piece(n)).await;
    }
    // In time, and in the last moment.
    for (time, loads) in [(Duration::from_millis(200), 1), (Duration::MAX, 2)] {
        queue::play_index(&r.state, 0).await.unwrap();
        if time == Duration::MAX {
            r.until_queued(loads).await;
        } else {
            tokio::time::sleep(time).await;
        }
        let _ = queue::clear(State(r.state.clone())).await;
        r.until(|s| s.state == PlayState::Stopped).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(r.audio.snapshot().state, PlayState::Stopped);
        for n in 0..2 {
            r.add(&r.piece(n)).await;
        }
    }
    // What was heard of the second song is at most what had been queued.
    let extra = r.heard().len() - 2 * PIECE;
    assert!(extra < 48_000 * 3 / 10, "{extra} frames too many");
}
