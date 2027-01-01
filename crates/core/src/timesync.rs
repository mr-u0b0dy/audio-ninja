// SPDX-License-Identifier: Apache-2.0

//! NTP-style time synchronisation over UDP.
//!
//! A client sends a request stamped `t1` on its clock. The server stamps
//! `t2` when the request arrives and `t3` just before it replies. The client
//! stamps `t4` on arrival and feeds the four timestamps to a
//! [`ClockEstimator`].
//!
//! [`audio_ninja_proto::timesync`] has the packets.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UdpSocket;

use crate::clock::{Clock, ClockEstimator, SyncSample};
pub use audio_ninja_proto::timesync::{
    PacketKind, TimeSyncError, TimeSyncPacket, MAGIC, PACKET_LEN, VERSION,
};

/// Answers time-sync requests on `socket` with `clock`'s time, until the
/// socket fails. Anything that is not a valid request is ignored.
pub async fn serve(socket: UdpSocket, clock: Arc<dyn Clock>) -> std::io::Result<()> {
    let mut buf = [0u8; 64];
    loop {
        let (n, from) = socket.recv_from(&mut buf).await?;
        let t2 = clock.now_ns();
        let Ok(req) = TimeSyncPacket::decode(&buf[..n]) else {
            continue;
        };
        if req.kind != PacketKind::Request {
            continue;
        }
        let mut resp = TimeSyncPacket {
            kind: PacketKind::Response,
            seq: req.seq,
            t1: req.t1,
            t2,
            t3: 0,
        };
        resp.t3 = clock.now_ns();
        // A client that went away is not the server's problem.
        let _ = socket.send_to(&resp.encode(), from).await;
    }
}

/// Keeps a [`ClockEstimator`] in step with one time-sync server.
pub struct TimeSyncClient {
    socket: UdpSocket,
    clock: Arc<dyn Clock>,
    seq: u32,
    pub estimator: ClockEstimator,
}

impl TimeSyncClient {
    pub async fn connect(server: SocketAddr, clock: Arc<dyn Clock>) -> std::io::Result<Self> {
        let bind: SocketAddr = if server.is_ipv4() {
            "0.0.0.0:0".parse().unwrap()
        } else {
            "[::]:0".parse().unwrap()
        };
        let socket = UdpSocket::bind(bind).await?;
        socket.connect(server).await?;
        Ok(Self {
            socket,
            clock,
            seq: 0,
            estimator: ClockEstimator::default(),
        })
    }

    /// One exchange. Late answers to earlier requests are skipped.
    pub async fn exchange(&mut self, timeout: Duration) -> Result<SyncSample, TimeSyncError> {
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        let t1 = self.clock.now_ns();
        self.socket
            .send(&TimeSyncPacket::request(seq, t1).encode())
            .await?;

        let wait = async {
            let mut buf = [0u8; 64];
            loop {
                let n = self.socket.recv(&mut buf).await?;
                let t4 = self.clock.now_ns();
                match TimeSyncPacket::decode(&buf[..n]) {
                    Ok(p) if p.kind == PacketKind::Response && p.seq == seq && p.t1 == t1 => {
                        return Ok::<_, TimeSyncError>(SyncSample {
                            t1,
                            t2: p.t2,
                            t3: p.t3,
                            t4,
                        });
                    }
                    _ => continue,
                }
            }
        };
        let sample = tokio::time::timeout(timeout, wait)
            .await
            .map_err(|_| TimeSyncError::Timeout(timeout))??;
        self.estimator.add(sample);
        Ok(sample)
    }

    /// `rounds` exchanges, `interval` apart. Timeouts are skipped; returns
    /// how many exchanges succeeded.
    pub async fn sync(&mut self, rounds: usize, interval: Duration, timeout: Duration) -> usize {
        let mut ok = 0;
        for i in 0..rounds {
            if self.exchange(timeout).await.is_ok() {
                ok += 1;
            }
            if i + 1 < rounds {
                tokio::time::sleep(interval).await;
            }
        }
        ok
    }
}
