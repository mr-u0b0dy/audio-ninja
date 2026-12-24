// SPDX-License-Identifier: Apache-2.0

//! The AES67 stream over loopback: RTP packets (1 ms, L24) stamped on the
//! PTP media clock and sent at their time, the SAP/SDP announcement and its
//! withdrawal, and no audio without PTP time.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::ptp::{PtpClock, PtpConfig, PtpMode};
use audio_ninja::sink::aes67::{Aes67Config, Aes67Stream};
use audio_ninja::sink::{SinkKind, SpeakerSink};

const MS: i64 = 1_000_000;

fn free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn local(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

fn ptp(mode: PtpMode, clock: Arc<MonotonicClock>) -> Arc<PtpClock> {
    let mut c = PtpConfig::multicast(mode, 0, Ipv4Addr::LOCALHOST);
    c.event_bind = local(free_port());
    c.general_bind = local(free_port());
    c.event_dest = local(free_port());
    c.general_dest = local(free_port());
    PtpClock::start(c, clock).unwrap()
}

fn receiver() -> (UdpSocket, SocketAddr) {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let addr = s.local_addr().unwrap();
    (s, addr)
}

fn stream(
    clock: Arc<MonotonicClock>,
    ptp: Arc<PtpClock>,
    dest: SocketAddr,
    sap: SocketAddr,
) -> Arc<Aes67Stream> {
    let mut c = Aes67Config::new(dest, 2, "Test stream");
    c.source = Some(Ipv4Addr::LOCALHOST);
    c.sap_dest = sap;
    Aes67Stream::new(c, clock, ptp).unwrap()
}

#[tokio::test]
async fn test_rtp_packets_are_stamped_on_ptp_time_and_sent_at_their_time() {
    let clock = Arc::new(MonotonicClock::new());
    let ptp = ptp(PtpMode::Lead, clock.clone());
    let (rx, dest) = receiver();
    let (_sap_rx, sap) = receiver();
    let s = stream(clock.clone(), ptp.clone(), dest, sap);
    let info = s.probe();
    assert_eq!(info.kind, SinkKind::Aes67);
    assert_eq!(info.channels, 2);
    assert!(s.open(44_100).is_err(), "44.1 kHz is refused");

    let mut sink = s.open(48_000).unwrap();
    sink.shared().running.store(true, Ordering::Release);
    let latency = s.config().latency_ns;
    let pts = clock.now_ns() + 50 * MS;
    // 100 ms of stereo: left 0.5, right -0.25, written in 10 ms blocks.
    let block: Vec<f32> = (0..480).flat_map(|_| [0.5f32, -0.25]).collect();
    for n in 0..10 {
        sink.write_timed(pts + n * 10 * MS, &block);
    }

    let mut buf = [0u8; 1500];
    let mut packets = Vec::new();
    while packets.len() < 99 {
        let (n, _) = rx.recv_from(&mut buf).expect("packet");
        packets.push((clock.now_ns(), buf[..n].to_vec()));
    }
    let (first_at, first) = &packets[0];
    assert_eq!(first.len(), 12 + 48 * 2 * 3, "1 ms of stereo L24");
    assert_eq!(first[0], 0x80, "RTP version 2");
    assert_eq!(first[1], 0x80 | 96, "marker on the first packet, PT 96");
    assert_eq!(packets[1].1[1], 96, "no marker after");
    let ts0 = u32::from_be_bytes(first[4..8].try_into().unwrap());
    let expected =
        ((ptp.ptp_ns(pts).unwrap() - latency) as i128 * 48_000 / 1_000_000_000) as u64 as u32;
    assert!(
        ts0.wrapping_sub(expected) <= 1 || expected.wrapping_sub(ts0) <= 1,
        "{ts0} vs {expected}"
    );
    let lateness = first_at - (pts - latency);
    // Never early (sending at once would be 50 ms early). Late by up to
    // 50 ms: macOS CI runners have woken the sender over 20 ms late. That
    // still catches sending the whole burst at its end (100 ms late).
    assert!(
        (-2 * MS..50 * MS).contains(&lateness),
        "first packet sent {lateness} ns after its time"
    );
    for (i, (_, p)) in packets.iter().enumerate() {
        let seq = u16::from_be_bytes([p[2], p[3]]);
        let ts = u32::from_be_bytes(p[4..8].try_into().unwrap());
        assert_eq!(
            seq,
            u16::from_be_bytes([first[2], first[3]]).wrapping_add(i as u16)
        );
        assert_eq!(ts, ts0.wrapping_add(48 * i as u32), "contiguous timestamps");
        assert_eq!(&p[12..15], &[0x40, 0x00, 0x00], "left 0.5 as L24");
        assert_eq!(&p[15..18], &[0xE0, 0x00, 0x00], "right -0.25 as L24");
    }
    // Paced: the last packet also left at its own time (98 ms after the
    // first's), never early. A late first packet is caught up, so the span
    // between the two is not a measure.
    let last_lateness = packets[98].0 - (pts + 98 * MS - latency);
    assert!(
        (-2 * MS..50 * MS).contains(&last_lateness),
        "last packet sent {last_lateness} ns after its time"
    );
    ptp.stop();
}

#[tokio::test]
async fn test_sap_announces_the_sdp_and_withdraws_it() {
    let clock = Arc::new(MonotonicClock::new());
    let ptp = ptp(PtpMode::Lead, clock.clone());
    let (_rx, dest) = receiver();
    let (sap_rx, sap) = receiver();
    sap_rx.set_nonblocking(true).unwrap();
    // Async, so the announcer task runs while the test waits.
    let sap_rx = tokio::net::UdpSocket::from_std(sap_rx).unwrap();
    let s = stream(clock, ptp.clone(), dest, sap);
    let task = tokio::spawn(s.clone().announce_forever());

    let mut buf = [0u8; 2048];
    let n = tokio::time::timeout(Duration::from_secs(2), sap_rx.recv(&mut buf))
        .await
        .expect("announcement within 2 s")
        .unwrap();
    let p = &buf[..n];
    assert_eq!(p[0], 0x20, "SAP v1 announce");
    assert_eq!(&p[4..8], &[127, 0, 0, 1], "origin");
    assert_eq!(&p[8..24], b"application/sdp\0");
    let hash = [p[2], p[3]];
    let sdp = std::str::from_utf8(&p[24..]).unwrap();
    for line in [
        "s=Test stream",
        &format!("m=audio {} RTP/AVP 96", dest.port()),
        "c=IN IP4 127.0.0.1",
        "a=rtpmap:96 L24/48000/2",
        "a=ptime:1",
        &format!("a=ts-refclk:ptp=IEEE1588-2008:{}:0", ptp.identity()),
        "a=mediaclk:direct=0",
    ] {
        assert!(
            sdp.split("\r\n").any(|l| l == line),
            "missing {line:?} in\n{sdp}"
        );
    }
    assert_eq!(s.current_sdp(), sdp);

    task.abort();
    s.withdraw();
    tokio::time::timeout(Duration::from_secs(2), sap_rx.recv(&mut buf))
        .await
        .expect("deletion within 2 s")
        .unwrap();
    assert_eq!(buf[0], 0x24, "SAP delete");
    assert_eq!([buf[2], buf[3]], hash, "same message id");
    ptp.stop();
}

#[tokio::test]
async fn test_no_audio_without_ptp_time() {
    let clock = Arc::new(MonotonicClock::new());
    // Following with nobody to follow: no PTP time.
    let ptp = ptp(PtpMode::Follow, clock.clone());
    let (rx, dest) = receiver();
    let (_sap_rx, sap) = receiver();
    let s = stream(clock.clone(), ptp.clone(), dest, sap);
    assert!(
        s.probe().name.contains("waiting for PTP time"),
        "{}",
        s.probe().name
    );
    let mut sink = s.open(48_000).unwrap();
    let pts = clock.now_ns() + 20 * MS;
    sink.write_timed(pts, &vec![0.1; 960 * 2]);
    rx.set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let mut buf = [0u8; 1500];
    assert!(rx.recv(&mut buf).is_err(), "nothing sent");
    ptp.stop();
}

/// The daemon clock runs 300 ppm fast against the grandmaster: the stream
/// stays contiguous, and its stamps keep tracking PTP time by slipping
/// samples.
#[tokio::test]
async fn test_stamps_track_ptp_time_under_drift() {
    use audio_ninja::clock::SkewedClock;
    use audio_ninja::ptp::PtpRole;

    let gm_clock = Arc::new(MonotonicClock::new());
    let daemon_clock = Arc::new(SkewedClock {
        base: MonotonicClock::new(),
        offset_ns: 0,
        drift_ppm: 300.0,
    });
    let (a, b, c, d) = (free_port(), free_port(), free_port(), free_port());
    let cfg = |mode, own: (u16, u16), peer: (u16, u16)| {
        let mut x = PtpConfig::multicast(mode, 0, Ipv4Addr::LOCALHOST);
        x.event_bind = local(own.0);
        x.general_bind = local(own.1);
        x.event_dest = local(peer.0);
        x.general_dest = local(peer.1);
        x.sync_interval = Duration::from_millis(50);
        x.announce_interval = Duration::from_millis(200);
        x
    };
    let gm = PtpClock::start(cfg(PtpMode::Lead, (a, b), (c, d)), gm_clock).unwrap();
    let follower =
        PtpClock::start(cfg(PtpMode::Follow, (c, d), (a, b)), daemon_clock.clone()).unwrap();
    for _ in 0..300 {
        if follower.status().synced {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(follower.status().role, PtpRole::Following);
    // Let the drift estimate settle.
    tokio::time::sleep(Duration::from_millis(1500)).await;

    let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
    rx.set_nonblocking(true).unwrap();
    let rx = tokio::net::UdpSocket::from_std(rx).unwrap();
    let dest = rx.local_addr().unwrap();
    let (_sap_rx, sap) = receiver();
    let mut conf = Aes67Config::new(dest, 1, "Drift");
    conf.source = Some(Ipv4Addr::LOCALHOST);
    conf.sap_dest = sap;
    let s = Aes67Stream::new(conf, daemon_clock.clone(), follower.clone()).unwrap();
    let mut sink = s.open(48_000).unwrap();
    // 1 s of a ramp whose L24 value is the frame number, so the receiver
    // sees exactly which frames each packet carries.
    let pts0 = daemon_clock.now_ns() + 30 * MS;
    let latency = s.config().latency_ns;
    for n in 0..100usize {
        let block: Vec<f32> = (0..480)
            .map(|f| (n * 480 + f) as f32 / 8_388_607.0)
            .collect();
        sink.write_timed(pts0 + n as i64 * 10 * MS, &block);
    }
    let mut buf = [0u8; 1500];
    let mut last_ts: Option<u32> = None;
    let mut last_frame: Option<i64> = None;
    let (mut skips, mut repeats, mut packets, mut worst) = (0, 0, 0, 0i64);
    while let Ok(Ok(n)) = tokio::time::timeout(Duration::from_millis(300), rx.recv(&mut buf)).await
    {
        assert_eq!(n, 12 + 48 * 3);
        let ts = u32::from_be_bytes(buf[4..8].try_into().unwrap());
        if let Some(prev) = last_ts {
            assert_eq!(ts, prev.wrapping_add(48), "contiguous timestamps");
        }
        last_ts = Some(ts);
        let frames: Vec<i64> = buf[12..n]
            .chunks(3)
            .map(|b| i32::from_be_bytes([0, b[0], b[1], b[2]]) as i64)
            .collect();
        for &f in &frames {
            if let Some(prev) = last_frame {
                match f - prev {
                    1 => {}
                    2 => skips += 1,
                    0 => repeats += 1,
                    d => panic!("frame {prev} then {f} (step {d})"),
                }
            }
            last_frame = Some(f);
        }
        // The packet's first frame is due at pts0 + frame/rate; its stamp
        // must be that moment's PTP time minus the latency.
        let due = pts0 + frames[0] * 1_000_000_000 / 48_000;
        let ideal = ((follower.ptp_ns(due).unwrap() - latency) as i128 * 48_000 / 1_000_000_000)
            as u64 as u32;
        worst = worst.max((ts.wrapping_sub(ideal) as i32 as i64).abs());
        packets += 1;
    }
    println!("{packets} packets, {skips} frames skipped, {repeats} repeated; stamps within {worst} samples of PTP time");
    assert!(packets > 900, "only {packets} packets");
    // 300 ppm fast: about 14 of 48000 frames must go.
    assert!(
        (8..=20).contains(&(skips - repeats)),
        "net {} slips",
        skips - repeats
    );
    // The follower's fit moves by tens of µs between packetising (up
    // front) and this check; a sample is 21 µs. Unslipped, the error would
    // grow to ~14 samples.
    assert!(worst <= 6, "stamps {worst} samples off PTP time");
    gm.stop();
    follower.stop();
}
