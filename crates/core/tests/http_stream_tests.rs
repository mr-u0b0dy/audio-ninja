// SPDX-License-Identifier: Apache-2.0

//! HTTP audio streams: what a client receives decodes as valid WAV, L16 and
//! FLAC (checked with symphonia, and with `ffprobe` when it is installed);
//! audio is released ahead of its time by the sink's lead and the rest of the
//! player buffering is reported as latency; silence keeps idle clients fed;
//! clients can drop and reconnect; tokens admit only who they should.

use std::io::Cursor;
use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::sink::http_stream::{
    self, stream_path, StreamError, StreamFormat, StreamHub, Subscription,
};
use audio_ninja::sink::{
    list_sinks, open_sink, open_sink_with_channels, probe_sink, SinkKind, SpeakerSink,
};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

const RATE: u32 = 48_000;

fn hub() -> (Arc<StreamHub>, Arc<MonotonicClock>) {
    let clock = Arc::new(MonotonicClock::new());
    (StreamHub::new(clock.clone()), clock)
}

fn localhost() -> IpAddr {
    "127.0.0.1".parse().unwrap()
}

/// A 440 Hz tone at half scale, left; silence right.
fn tone(frames: usize, start: usize) -> Vec<f32> {
    let mut v = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = (start + i) as f32 / RATE as f32;
        v.push(0.5 * (2.0 * std::f32::consts::PI * 440.0 * t).sin());
        v.push(0.0);
    }
    v
}

/// Read what the client gets for `dur`.
async fn collect(sub: &mut Subscription, dur: Duration) -> Vec<u8> {
    let mut out = Vec::new();
    let deadline = tokio::time::Instant::now() + dur;
    while let Ok(Some(b)) = tokio::time::timeout_at(deadline, sub.next_bytes()).await {
        out.extend_from_slice(&b);
    }
    out
}

/// Feed `secs` of tone to `sink`, block by block in real time, due now.
async fn feed(sink: &mut dyn SpeakerSink, clock: &MonotonicClock, secs: f32) {
    let block = 1024;
    let blocks = (secs * RATE as f32 / block as f32) as usize;
    let start = clock.now_ns() + sink.lead_ns();
    for b in 0..blocks {
        let pts = start + (b * block) as i64 * 1_000_000_000 / RATE as i64;
        // Write a little ahead of release, as the engine does.
        while clock.now_ns() < pts - sink.lead_ns() - 50_000_000 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(sink.write_timed(pts, &tone(block, b * block)), block);
    }
}

/// Decode with symphonia: (rate, channels, interleaved samples as f32).
fn decode(bytes: Vec<u8>, ext: &str) -> (u32, usize, Vec<f32>) {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .expect("probe");
    let track = format.default_track(TrackType::Audio).expect("track");
    let params = track.codec_params.as_ref().unwrap().audio().unwrap();
    let rate = params.sample_rate.expect("rate");
    let channels = params.channels.as_ref().expect("channels").count();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default().verify(true))
        .expect("decoder");
    let mut out = Vec::new();
    let mut samples = Vec::<f32>::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // A stream cut off mid-way ends in an incomplete packet.
            Err(Error::IoError(_)) => break,
            Err(e) => panic!("packet: {e}"),
        };
        let Ok(decoded) = decoder.decode(&packet) else {
            break;
        };
        decoded.copy_to_vec_interleaved(&mut samples);
        out.extend_from_slice(&samples);
    }
    (rate, channels, out)
}

fn peak(samples: &[f32], channel: usize) -> f32 {
    samples
        .chunks(2)
        .map(|f| f[channel].abs())
        .fold(0.0, f32::max)
}

/// `ffprobe` on bytes, when it is installed: (codec, rate, channels).
fn ffprobe(bytes: &[u8], ext: &str) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(format!("s.{ext}"));
    std::fs::write(&path, bytes).unwrap();
    let mut cmd = std::process::Command::new("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "stream=codec_name,sample_rate,channels",
        "-of",
        "csv=p=0",
    ]);
    if ext == "l16" {
        cmd.args(["-f", "s16be", "-ar", "48000", "-ac", "2"]);
    }
    let out = cmd.arg(&path).output().ok()?;
    assert!(
        out.status.success(),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

async fn stream_of(format: StreamFormat) -> Vec<u8> {
    let (hub, clock) = hub();
    let stream = hub.add_stream("test", 300).unwrap();
    let mut sink = stream.open(RATE).unwrap();
    let mut sub = stream.subscribe(format);
    let reader = tokio::spawn(async move { collect(&mut sub, Duration::from_millis(900)).await });
    feed(&mut sink, &clock, 0.5).await;
    reader.await.unwrap()
}

#[tokio::test]
async fn test_wav_stream_is_valid() {
    let bytes = stream_of(StreamFormat::Wav).await;
    assert_eq!(&bytes[..4], b"RIFF");
    let (rate, ch, samples) = decode(bytes.clone(), "wav");
    assert_eq!((rate, ch), (RATE, 2));
    assert!(
        samples.len() / 2 >= RATE as usize / 3,
        "{} frames",
        samples.len() / 2
    );
    assert!(
        (peak(&samples, 0) - 0.5).abs() < 0.01,
        "left carries the tone"
    );
    assert!(peak(&samples, 1) < 1e-3, "right is silent");
    if let Some(probe) = ffprobe(&bytes, "wav") {
        assert_eq!(probe, "pcm_s16le,48000,2");
    }
}

#[tokio::test]
async fn test_flac_stream_is_valid() {
    let bytes = stream_of(StreamFormat::Flac).await;
    assert_eq!(&bytes[..4], b"fLaC");
    assert!(bytes.len() > 10_000, "{} bytes", bytes.len());
    let (rate, ch, samples) = decode(bytes.clone(), "flac");
    assert_eq!((rate, ch), (RATE, 2));
    assert!(samples.len() / 2 >= RATE as usize / 3);
    assert!((peak(&samples, 0) - 0.5).abs() < 0.01);
    if let Some(probe) = ffprobe(&bytes, "flac") {
        assert_eq!(probe, "flac,48000,2");
    }
}

#[tokio::test]
async fn test_l16_stream_is_raw_big_endian() {
    let bytes = stream_of(StreamFormat::L16).await;
    assert_eq!(bytes.len() % 4, 0, "whole stereo frames");
    let samples: Vec<f32> = bytes
        .chunks(2)
        .map(|b| i16::from_be_bytes([b[0], b[1]]) as f32 / 32_767.0)
        .collect();
    assert!((peak(&samples, 0) - 0.5).abs() < 0.01);
    assert!(peak(&samples, 1) < 1e-3);
    if let Some(probe) = ffprobe(&bytes, "l16") {
        assert_eq!(probe, "pcm_s16be,48000,2");
    }
}

#[tokio::test]
async fn test_idle_clients_get_real_time_silence() {
    let (hub, _) = hub();
    let stream = hub.add_stream("idle", 1000).unwrap();
    let mut sub = stream.subscribe(StreamFormat::L16);
    let bytes = collect(&mut sub, Duration::from_millis(500)).await;
    let ms = bytes.len() as f64 / 4.0 / RATE as f64 * 1000.0;
    assert!(
        (380.0..=520.0).contains(&ms),
        "{ms} ms of silence in 500 ms"
    );
    assert!(bytes.iter().all(|&b| b == 0));
}

#[tokio::test]
async fn test_audio_is_released_by_the_lead_and_latency_reported() {
    let (hub, clock) = hub();
    let stream = hub.add_stream("lead", 1000).unwrap();
    let mut sink = stream.open(RATE).unwrap();
    // 1000 ms of player buffering: 200 ms sent early, 800 ms reported.
    assert_eq!(sink.lead_ns(), 200_000_000);
    assert_eq!(
        sink.shared().device_latency_ns.load(Ordering::Relaxed),
        800_000_000
    );
    let status = stream.status();
    assert_eq!(
        (status.buffer_ms, status.compensated_ms, status.latency_ms),
        (1000, 200, 800)
    );
    assert!(status.in_use);

    let mut sub = stream.subscribe(StreamFormat::L16);
    // Due in 500 ms: released at 300 ms.
    let pts = clock.now_ns() + 500_000_000;
    let start = Instant::now();
    sink.write_timed(pts, &vec![0.5; 2048]);
    let first_loud = loop {
        let b = tokio::time::timeout(Duration::from_secs(2), sub.next_bytes())
            .await
            .expect("data")
            .expect("open");
        if b.iter().any(|&x| x != 0) {
            break start.elapsed();
        }
    };
    let ms = first_loud.as_millis();
    assert!((280..=400).contains(&ms), "released after {ms} ms");
}

#[tokio::test]
async fn test_flush_drops_queued_audio() {
    let (hub, clock) = hub();
    let stream = hub.add_stream("flush", 300).unwrap();
    let mut sink = stream.open(RATE).unwrap();
    sink.shared().running.store(true, Ordering::Release);
    let mut sub = stream.subscribe(StreamFormat::L16);
    sink.write_timed(clock.now_ns() + 400_000_000, &vec![0.5; 4096]);
    assert!(sink.shared().flush_and_wait(Duration::from_secs(1)));
    let bytes = collect(&mut sub, Duration::from_millis(500)).await;
    assert!(!bytes.is_empty());
    assert!(bytes.iter().all(|&b| b == 0), "flushed audio was sent");
}

#[tokio::test]
async fn test_clients_reconnect_and_are_counted() {
    let (hub, _) = hub();
    let stream = hub.add_stream("again", 1000).unwrap();
    let mut first = stream.subscribe(StreamFormat::Wav);
    assert_eq!(first.next_bytes().await.unwrap().len(), 44);
    assert_eq!(stream.clients(), 1);
    drop(first);
    assert_eq!(stream.clients(), 0);
    let mut second = stream.subscribe(StreamFormat::Wav);
    assert_eq!(second.next_bytes().await.unwrap().len(), 44);
    assert!(
        !second.next_bytes().await.unwrap().is_empty(),
        "audio follows"
    );
    let s = stream.status();
    assert_eq!((s.clients, s.connects, s.disconnects), (1, 2, 1));
}

#[tokio::test]
async fn test_rate_change_ends_connections() {
    let (hub, clock) = hub();
    let stream = hub.add_stream("rate", 300).unwrap();
    let mut sub = stream.subscribe(StreamFormat::Wav);
    assert_eq!(sub.sample_rate(), 48_000);
    sub.next_bytes().await.unwrap(); // header
    let mut sink = stream.open(44_100).unwrap();
    sink.write_timed(clock.now_ns() + sink.lead_ns(), &vec![0.1; 2048]);
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        while sub.next_bytes().await.is_some() {}
    })
    .await;
    assert!(ended.is_ok(), "the 48 kHz client is ended");
    let mut again = stream.subscribe(StreamFormat::Wav);
    let header = again.next_bytes().await.unwrap();
    assert_eq!(
        u32::from_le_bytes(header[24..28].try_into().unwrap()),
        44_100
    );
    assert!(stream.open(12_345).is_err());
}

#[tokio::test]
async fn test_removed_stream_ends_connections() {
    let (hub, _) = hub();
    let stream = hub.add_stream("gone", 1000).unwrap();
    let mut sub = stream.subscribe(StreamFormat::L16);
    drop(stream);
    assert!(hub.remove("http:gone"));
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        while sub.next_bytes().await.is_some() {}
    })
    .await;
    assert!(ended.is_ok());
}

#[test]
fn test_tokens() {
    let (hub, _) = hub();
    let stream = hub.add_stream("tok", 1000).unwrap();
    let share = stream.share_token().to_string();
    let renderer: IpAddr = "192.168.1.40".parse().unwrap();
    let other: IpAddr = "192.168.1.41".parse().unwrap();

    let (s, f) = hub.resolve("http:tok.flac", &share, other).unwrap();
    assert_eq!((s.sink_id(), f), ("http:tok", StreamFormat::Flac));

    let t = stream.issue_token(renderer);
    assert!(hub.resolve("http:tok.wav", &t, renderer).is_ok());
    assert!(
        hub.resolve("http:tok.wav", &t, renderer).is_ok(),
        "reusable (HEAD, then GET)"
    );
    let mapped: IpAddr = "::ffff:192.168.1.40".parse().unwrap();
    assert!(hub.resolve("http:tok.wav", &t, mapped).is_ok());
    assert_eq!(
        hub.resolve("http:tok.wav", &t, other).err(),
        Some(StreamError::Forbidden)
    );
    assert_eq!(
        hub.resolve("http:tok.wav", "", renderer).err(),
        Some(StreamError::Forbidden)
    );
    assert_eq!(
        hub.resolve("http:tok.wav", "nope", renderer).err(),
        Some(StreamError::Forbidden)
    );
    stream.revoke_tokens();
    assert_eq!(
        hub.resolve("http:tok.wav", &t, renderer).err(),
        Some(StreamError::Forbidden)
    );
    assert!(hub.resolve("http:tok.wav", &share, localhost()).is_ok());

    assert_eq!(
        hub.resolve("http:nope.wav", &share, renderer).err(),
        Some(StreamError::NotFound)
    );
    assert_eq!(
        hub.resolve("http:tok.mp3", &share, renderer).err(),
        Some(StreamError::BadFormat)
    );
    assert_eq!(
        hub.resolve("http:tok", &share, renderer).err(),
        Some(StreamError::BadFormat)
    );

    assert!(stream_path("http:tok", StreamFormat::Wav, &share).ends_with(&share));
    assert!(hub.add_stream("tok", 1000).is_err(), "names are unique");
    assert!(hub.add_stream("Bad Name", 1000).is_err());
}

#[test]
fn test_registered_streams_are_not_listed_as_user_sinks() {
    let (hub, _) = hub();
    hub.add_stream("mine", 1000).unwrap();
    let cast = hub.register("cast:abc", 3000);
    assert_eq!(cast.buffer_ms(), 3000);
    assert!(Arc::ptr_eq(&cast, &hub.register("cast:abc", 2500)));
    assert_eq!(cast.buffer_ms(), 2500);
    let ids: Vec<String> = hub.sinks().into_iter().map(|s| s.id).collect();
    assert_eq!(ids, ["http:mine"]);
    assert_eq!(hub.streams().len(), 2);
}

#[test]
fn test_url_toward_a_renderer() {
    let (hub, _) = hub();
    hub.set_port(8080);
    let url = hub
        .url_toward(localhost(), "/stream/http:x.wav?t=1")
        .unwrap();
    assert_eq!(url, "http://127.0.0.1:8080/stream/http:x.wav?t=1");
}

/// The global hub behind `http:` sink ids (installed once per test binary).
#[test]
fn test_http_sinks_through_the_sink_registry() {
    let clock = Arc::new(MonotonicClock::new());
    let hub = StreamHub::new(clock);
    let _ = http_stream::install(hub);
    let hub = http_stream::installed().unwrap();
    hub.add_stream("registry", 1000).unwrap();

    let info = probe_sink("http:registry").unwrap();
    assert_eq!(info.kind, SinkKind::HttpStream);
    assert_eq!(info.channels, 2);
    assert!(info.capabilities.stereo_zone);
    assert!(!info.capabilities.discrete_channels);
    assert!(list_sinks().iter().any(|s| s.id == "http:registry"));
    // Nothing else claims to be a stereo zone.
    assert!(list_sinks()
        .iter()
        .filter(|s| s.kind != SinkKind::HttpStream)
        .all(|s| !s.capabilities.stereo_zone));

    let sink = open_sink("http:registry", 44_100).unwrap();
    assert_eq!((sink.channels(), sink.sample_rate()), (2, 44_100));
    assert!(open_sink_with_channels("http:registry", 48_000, 3).is_err());
    assert!(probe_sink("http:missing").is_err());
    assert!(probe_sink("http:Bad").is_err());
}
