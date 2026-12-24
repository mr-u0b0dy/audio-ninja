// SPDX-License-Identifier: Apache-2.0

//! Time sync over real UDP on localhost, with a server clock that is offset
//! and drifting relative to the client's.

use std::sync::Arc;
use std::time::Duration;

use audio_ninja::clock::{Clock, MonotonicClock, SkewedClock};
use audio_ninja::timesync::{serve, TimeSyncClient, TimeSyncError, TimeSyncPacket};
use tokio::net::UdpSocket;

const MS: i64 = 1_000_000;

async fn start_server(clock: Arc<dyn Clock>) -> std::net::SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    tokio::spawn(serve(socket, clock));
    addr
}

#[tokio::test]
async fn test_client_learns_server_offset() {
    let base = MonotonicClock::new();
    let server_clock: Arc<dyn Clock> = Arc::new(SkewedClock {
        base: base.clone(),
        offset_ns: 250 * MS,
        drift_ppm: 50.0,
    });
    let addr = start_server(server_clock.clone()).await;

    let mut client = TimeSyncClient::connect(addr, Arc::new(base.clone()))
        .await
        .unwrap();
    let ok = client
        .sync(20, Duration::from_millis(5), Duration::from_millis(500))
        .await;
    assert_eq!(ok, 20);
    assert!(client.estimator.is_synced());

    // The client's view of server time matches the server's own reading.
    let predicted = client.estimator.to_remote(base.now_ns()).unwrap();
    let actual = server_clock.now_ns();
    assert!(
        (predicted - actual).abs() < MS,
        "predicted {predicted}, server {actual}"
    );
    // Localhost round trips are well under a millisecond.
    assert!(client.estimator.min_delay_ns().unwrap() < MS);
}

#[tokio::test]
async fn test_server_ignores_garbage() {
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let addr = start_server(clock.clone()).await;

    let junk = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    junk.send_to(b"hello", addr).await.unwrap();
    let mut response = TimeSyncPacket::request(1, 2).encode();
    response[5] = 2; // a response is not a request
    junk.send_to(&response, addr).await.unwrap();

    let mut client = TimeSyncClient::connect(addr, clock).await.unwrap();
    client.exchange(Duration::from_millis(500)).await.unwrap();
}

#[tokio::test]
async fn test_silent_server_times_out() {
    // Bound but never read: requests go nowhere.
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = silent.local_addr().unwrap();
    let mut client = TimeSyncClient::connect(addr, Arc::new(MonotonicClock::new()))
        .await
        .unwrap();
    let err = client
        .exchange(Duration::from_millis(50))
        .await
        .unwrap_err();
    assert!(matches!(err, TimeSyncError::Timeout(_)), "{err}");
    assert_eq!(client.estimator.sample_count(), 0);
}
