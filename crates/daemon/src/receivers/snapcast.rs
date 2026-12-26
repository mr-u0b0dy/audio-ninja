// SPDX-License-Identifier: Apache-2.0

//! The Snapcast receiver: Audio Ninja as a client of a Snapcast server.
//!
//! Unlike the other receivers it does not wait for a sender. It connects
//! to the server it is set to, or to the first one announced over mDNS, and
//! stays connected: the server sends audio whenever it plays. The protocol
//! is `audio_ninja::receiver::snapcast`.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{info, warn};

use audio_ninja::receiver::snapcast::{self, DEFAULT_PORT};
use audio_ninja::receiver::{is_local_network, raop::device_id};

use super::playout::Playout;
use super::raop::raised;
use super::{lock, parse_server, Receiver, ReceiverConfig, Running};
use crate::AppState;

pub const ID: &str = "snapcast";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Between attempts: this long at first, up to the longest.
const RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);
/// A connection that lasted this long was a good one.
const GOOD: Duration = Duration::from_secs(10);
const END_WAIT: Duration = Duration::from_secs(3);

/// The receiver: stopped, or connected to a server or trying to be.
pub struct SnapcastReceiver {
    running: Mutex<Option<Client>>,
    mdns: bool,
}

struct Client {
    status: Arc<Mutex<Running>>,
    closing: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl SnapcastReceiver {
    /// Looks for servers over mDNS if `mdns`.
    pub fn new(mdns: bool) -> Self {
        Self {
            running: Mutex::default(),
            mdns,
        }
    }

    async fn run(&self, state: AppState, config: ReceiverConfig) -> Result<(), String> {
        if config.server.is_none() && !self.mdns {
            return Err("mDNS is turned off (--no-mdns), so give the server's address".to_string());
        }
        let status = Arc::new(Mutex::new(Running::default()));
        let (closing, closed) = watch::channel(false);
        let link = Link {
            state,
            config,
            status: status.clone(),
        };
        *lock(&self.running) = Some(Client {
            status,
            closing,
            task: tokio::spawn(link.keep(closed)),
        });
        Ok(())
    }

    async fn halt(&self) {
        let Some(mut c) = lock(&self.running).take() else {
            return;
        };
        let _ = c.closing.send(true);
        if tokio::time::timeout(END_WAIT, &mut c.task).await.is_err() {
            c.task.abort();
        }
        info!("Snapcast receiver stopped");
    }
}

impl Receiver for SnapcastReceiver {
    fn id(&self) -> &'static str {
        ID
    }

    fn label(&self) -> &'static str {
        "Snapcast"
    }

    fn default_port(&self) -> u16 {
        DEFAULT_PORT
    }

    fn connects_out(&self) -> bool {
        true
    }

    fn start(&self, state: AppState, config: ReceiverConfig) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(self.run(state, config))
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.halt())
    }

    fn running(&self) -> Option<Running> {
        lock(&self.running)
            .as_ref()
            .map(|c| lock(&c.status).clone())
    }
}

/// Whether `address` is this Audio Ninja's own Snapcast server, which would
/// play what it is played.
fn is_own(address: SocketAddr) -> bool {
    audio_ninja::sink::snapcast::installed().is_some_and(|s| s.is_at(address))
}

struct Link {
    state: AppState,
    config: ReceiverConfig,
    status: Arc<Mutex<Running>>,
}

impl Link {
    fn show(&self, connected_to: Option<SocketAddr>, warning: Option<String>) {
        let new = Running {
            connected_to,
            warning,
            ..Running::default()
        };
        let changed = {
            let mut s = lock(&self.status);
            let changed = *s != new;
            *s = new;
            changed
        };
        if changed {
            self.state.events.nudge();
        }
    }

    /// Stay connected until `closed`.
    async fn keep(self, mut closed: watch::Receiver<bool>) {
        let mut retry = RETRY;
        let mut last = String::new();
        loop {
            let started = Instant::now();
            let end = tokio::select! {
                r = self.connect() => r,
                () = raised(&mut closed) => return,
            };
            let end = match end {
                Ok((stream, address)) => self.play(stream, address, &closed).await,
                Err(e) => Err(e),
            };
            if *closed.borrow() {
                return;
            }
            let problem = end.err().unwrap_or_else(|| "the connection ended".into());
            if problem != last {
                warn!("Snapcast receiver: {problem}");
                last.clone_from(&problem);
            }
            self.show(None, Some(format!("not connected: {problem}")));
            if started.elapsed() > GOOD {
                retry = RETRY;
            }
            tokio::select! {
                () = tokio::time::sleep(retry) => {}
                () = raised(&mut closed) => return,
            }
            retry = (retry * 2).min(MAX_RETRY);
        }
    }

    async fn address(&self) -> Result<SocketAddr, String> {
        let Some(server) = &self.config.server else {
            self.show(
                None,
                Some("looking for a Snapcast server on the network".into()),
            );
            return snapcast::find_server(|a| is_local_network(a.ip()) && !is_own(a))
                .await
                .map_err(|e| format!("cannot look for servers (mDNS: {e})"));
        };
        let (host, port) = parse_server(server)?;
        let port = port.or(self.config.port).unwrap_or(DEFAULT_PORT);
        let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|e| format!("cannot find {host}: {e}"))?
            .collect();
        found
            .iter()
            .find(|a| a.is_ipv4())
            .or(found.first())
            .copied()
            .ok_or_else(|| format!("cannot find {host}"))
    }

    async fn connect(&self) -> Result<(TcpStream, SocketAddr), String> {
        let address = self.address().await?;
        if is_own(address) {
            return Err(format!("{address} is this Audio Ninja's own server"));
        }
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(address))
            .await
            .map_err(|_| format!("{address} does not answer"))?
            .map_err(|e| format!("cannot connect to {address}: {e}"))?;
        Ok((stream, address))
    }

    async fn play(
        &self,
        stream: TcpStream,
        address: SocketAddr,
        closed: &watch::Receiver<bool>,
    ) -> Result<(), String> {
        info!("Snapcast receiver: connected to {address}");
        self.show(Some(address), None);
        let ip: IpAddr = address.ip();
        let playout = Playout::new(self.state.clone(), ID, ip).await;
        let clock = self.state.engine.read().await.audio().clock();
        let identity = self.config.identity.as_deref().unwrap_or_default();
        let hello = snapcast::hello(
            &format!("audio-ninja-{}", device_id(identity).to_lowercase()),
            self.config.display_name(),
        );
        let (events_tx, events) = mpsc::channel(64);
        let (commands, mut orders) = mpsc::channel(8);
        let volume = playout.volume();
        let session = snapcast::run(stream, &hello, clock, volume, &events_tx, &mut orders);
        playout.run(session, events, commands, closed.clone()).await
    }
}
