// SPDX-License-Identifier: Apache-2.0

//! The software PTP clock over loopback: a follower on a skewed clock agrees
//! with a leader, and Auto mode yields to a better master and takes over
//! when it goes quiet. Unicast loopback stands in for the multicast group.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use audio_ninja::clock::{Clock, MonotonicClock, SkewedClock};
use audio_ninja::ptp::{PtpClock, PtpConfig, PtpMode, PtpRole};

fn free_ports(n: usize) -> Vec<u16> {
    let socks: Vec<UdpSocket> = (0..n)
        .map(|_| UdpSocket::bind("127.0.0.1:0").unwrap())
        .collect();
    socks
        .iter()
        .map(|s| s.local_addr().unwrap().port())
        .collect()
}

fn local(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

/// A config bound to `own` (event, general) that sends to `peer`.
fn config(mode: PtpMode, priority1: u8, own: (u16, u16), peer: (u16, u16)) -> PtpConfig {
    let mut c = PtpConfig::multicast(mode, 0, Ipv4Addr::LOCALHOST);
    c.priority1 = priority1;
    c.event_bind = local(own.0);
    c.general_bind = local(own.1);
    c.event_dest = local(peer.0);
    c.general_dest = local(peer.1);
    c.sync_interval = Duration::from_millis(50);
    c.announce_interval = Duration::from_millis(200);
    c
}

async fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..300 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn test_follower_agrees_with_leader() {
    let p = free_ports(4);
    let leader_clock = Arc::new(MonotonicClock::new());
    let follower_clock = Arc::new(SkewedClock {
        base: MonotonicClock::new(),
        offset_ns: 3_700_000_000,
        drift_ppm: 50.0,
    });
    let leader = PtpClock::start(
        config(PtpMode::Lead, 128, (p[0], p[1]), (p[2], p[3])),
        leader_clock.clone(),
    )
    .unwrap();
    let follower = PtpClock::start(
        config(PtpMode::Follow, 255, (p[2], p[3]), (p[0], p[1])),
        follower_clock.clone(),
    )
    .unwrap();

    wait_until("the follower to sync", || follower.status().synced).await;
    let status = follower.status();
    assert_eq!(status.role, PtpRole::Following);
    assert_eq!(status.grandmaster, Some(leader.identity().to_string()));
    assert_eq!(follower.grandmaster(), Some(leader.identity()));

    // Let the fit settle, then compare both clocks' PTP time at the same instant.
    tokio::time::sleep(Duration::from_millis(800)).await;
    let mut worst = 0i64;
    for _ in 0..20 {
        let a = leader.ptp_ns(leader_clock.now_ns()).unwrap();
        let b = follower.ptp_ns(follower_clock.now_ns()).unwrap();
        worst = worst.max((a - b).abs());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    println!(
        "worst PTP disagreement {:.3} ms, path delay {:?} µs",
        worst as f64 / 1e6,
        follower.status().path_delay_us
    );
    assert!(worst < 1_000_000, "follower off by {worst} ns");
    // PTP time is TAI: about now, plus 37 s.
    let utc = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64;
    let tai = leader.ptp_ns(leader_clock.now_ns()).unwrap();
    assert!((tai - utc - 37_000_000_000).abs() < 1_000_000_000);
    leader.stop();
    follower.stop();
}

#[tokio::test]
async fn test_auto_mode_leads_alone_yields_and_takes_over() {
    let p = free_ports(4);
    let clock = Arc::new(MonotonicClock::new());

    // Alone, Auto leads after three quiet announce intervals.
    let auto = PtpClock::start(
        config(PtpMode::Auto, 250, (p[2], p[3]), (p[0], p[1])),
        clock.clone(),
    )
    .unwrap();
    assert_eq!(auto.status().role, PtpRole::Listening);
    assert_eq!(auto.ptp_ns(clock.now_ns()), None);
    wait_until("auto to lead", || auto.status().role == PtpRole::Leading).await;
    assert_eq!(auto.grandmaster(), Some(auto.identity()));
    let epoch = auto.epoch();

    // A better master appears: Auto follows it.
    let better = PtpClock::start(
        config(PtpMode::Lead, 100, (p[0], p[1]), (p[2], p[3])),
        clock.clone(),
    )
    .unwrap();
    wait_until("auto to follow", || {
        auto.status().role == PtpRole::Following
    })
    .await;
    assert_eq!(auto.grandmaster(), Some(better.identity()));
    assert!(auto.epoch() > epoch, "the timescale change is signalled");

    // It goes quiet: Auto leads again.
    better.stop();
    wait_until("auto to take over", || {
        auto.status().role == PtpRole::Leading
    })
    .await;
    auto.stop();
}

#[tokio::test]
async fn test_follow_mode_never_leads() {
    let p = free_ports(4);
    let clock = Arc::new(MonotonicClock::new());
    let f = PtpClock::start(
        config(PtpMode::Follow, 250, (p[0], p[1]), (p[2], p[3])),
        clock.clone(),
    )
    .unwrap();
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(f.status().role, PtpRole::Listening);
    assert_eq!(f.ptp_ns(clock.now_ns()), None);
    f.stop();
}
