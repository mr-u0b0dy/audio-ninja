// SPDX-License-Identifier: Apache-2.0

//! The Sendspin receiver: Audio Ninja as a player that Sendspin servers,
//! such as Music Assistant, find over mDNS and connect to. The protocol is
//! `audio_ninja::receiver::sendspin`.
//!
//! Servers do not pair with it, so any server on the local network can
//! play to it while it is on, like the senders of the other receivers.
//! Connections from elsewhere are closed, and so are those of browsers.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};
use tracing::{debug, info, warn};

use audio_ninja::receiver::is_local_network;
use audio_ninja::receiver::sendspin::{self, Player, DEFAULT_PORT};
use audio_ninja::sink::sendspin::Identity;

use super::playout::Playout;
use super::raop::{keep_announced, raised};
use super::{lock, Receiver, ReceiverConfig, Running};
use crate::AppState;

pub const ID: &str = "sendspin";

/// The player's key, next to the setup file. (`sendspin-key` is the
/// server's.)
const KEY_FILE: &str = "sendspin-player-key";
const MAX_CONNECTIONS: usize = 8;
const END_WAIT: Duration = Duration::from_secs(3);
/// How often a change of the server that last played is looked for.
const LOOK: Duration = Duration::from_secs(5);

/// The receiver: stopped, or listening.
pub struct SendspinReceiver {
    running: Mutex<Option<Server>>,
    mdns: bool,
}

struct Server {
    address: SocketAddr,
    warning: Option<String>,
    closing: watch::Sender<bool>,
    accept: JoinHandle<()>,
    announcer: Option<JoinHandle<()>>,
}

impl SendspinReceiver {
    /// Announced over mDNS if `mdns`.
    pub fn new(mdns: bool) -> Self {
        Self {
            running: Mutex::default(),
            mdns,
        }
    }

    async fn run(&self, state: AppState, config: ReceiverConfig) -> Result<(), String> {
        let bind = SocketAddrV4::new(
            config.bind.unwrap_or(Ipv4Addr::UNSPECIFIED),
            config.port.unwrap_or(DEFAULT_PORT),
        );
        let identity = match state.setup_path() {
            Some(p) => {
                let path = p.with_file_name(KEY_FILE);
                Identity::load_or_create(&path)
                    .map_err(|e| format!("the key in {}: {e}", path.display()))?
            }
            // Nothing is kept: servers see a new player each time.
            None => Identity::generate(),
        };
        let listener = TcpListener::bind(bind)
            .await
            .map_err(|e| format!("cannot listen on {bind}: {e}"))?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        let name = config.display_name().to_string();
        let clock = state.engine.read().await.audio().clock();
        let player = Arc::new(Player::new(clock, identity, &name, config.last_server));
        let (closing, closed) = watch::channel(false);

        let mut warning = None;
        let mut announcer = None;
        if self.mdns {
            let (id, n, ip, port) = (player.client_id(), name.clone(), *bind.ip(), address.port());
            let started = tokio::task::spawn_blocking(move || {
                sendspin::announce(&id, &n, ip, port).map_err(|e| e.to_string())
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            match started {
                Ok(ad) => announcer = Some(tokio::spawn(keep_announced(ad, closed.clone()))),
                Err(e) => warning = Some(format!("it is not announced (mDNS: {e})")),
            }
        } else {
            warning = Some("mDNS is turned off (--no-mdns)".to_string());
        }
        let warning = warning.map(|w| {
            let w = format!("servers cannot find it: {w}");
            warn!("Sendspin receiver: {w}");
            w
        });
        info!(
            "Sendspin receiver \"{name}\" on {address}: Sendspin servers on the local network \
             can play to it"
        );
        *lock(&self.running) = Some(Server {
            address,
            warning,
            closing,
            accept: tokio::spawn(accept(state, player, listener, closed)),
            announcer,
        });
        Ok(())
    }

    async fn halt(&self) {
        let Some(mut s) = lock(&self.running).take() else {
            return;
        };
        let _ = s.closing.send(true);
        // The connections say goodbye, and stop what they play.
        if tokio::time::timeout(END_WAIT, &mut s.accept).await.is_err() {
            s.accept.abort();
        }
        if let Some(a) = s.announcer {
            let _ = tokio::time::timeout(END_WAIT, a).await;
        }
        info!("Sendspin receiver stopped");
    }
}

impl Receiver for SendspinReceiver {
    fn id(&self) -> &'static str {
        ID
    }

    fn label(&self) -> &'static str {
        "Sendspin (Music Assistant)"
    }

    fn default_port(&self) -> u16 {
        DEFAULT_PORT
    }

    fn start(&self, state: AppState, config: ReceiverConfig) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(self.run(state, config))
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.halt())
    }

    fn running(&self) -> Option<Running> {
        lock(&self.running).as_ref().map(|s| Running {
            address: Some(s.address),
            warning: s.warning.clone(),
            ..Running::default()
        })
    }
}

async fn accept(
    state: AppState,
    player: Arc<Player>,
    listener: TcpListener,
    mut closed: watch::Receiver<bool>,
) {
    let mut connections = JoinSet::new();
    let for_each = closed.clone();
    let mut last = player.last_server();
    let mut look = tokio::time::interval(LOOK);
    loop {
        tokio::select! {
            () = raised(&mut closed) => break,
            Some(_) = connections.join_next() => {}
            _ = look.tick() => remember(&state, &player, &mut last).await,
            r = listener.accept() => match r {
                Ok((stream, peer)) => {
                    if !is_local_network(peer.ip()) || connections.len() >= MAX_CONNECTIONS {
                        debug!("Sendspin receiver: refused {peer}");
                        continue;
                    }
                    let _ = stream.set_nodelay(true);
                    connections.spawn(serve(
                        state.clone(),
                        player.clone(),
                        stream,
                        peer,
                        for_each.clone(),
                    ));
                }
                Err(e) => {
                    debug!("Sendspin receiver: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }
    while connections.join_next().await.is_some() {}
    remember(&state, &player, &mut last).await;
}

/// Keep which server last played, so it goes first after a restart too.
async fn remember(state: &AppState, player: &Player, last: &mut Option<String>) {
    let now = player.last_server();
    if now != *last {
        last.clone_from(&now);
        state.receivers.set_last_server(state, ID, now).await;
    }
}

async fn serve(
    state: AppState,
    player: Arc<Player>,
    stream: TcpStream,
    peer: SocketAddr,
    closed: watch::Receiver<bool>,
) {
    debug!("Sendspin receiver: {peer} connected");
    let playout = Playout::new(state, ID, peer.ip()).await;
    let (events_tx, events) = mpsc::channel(64);
    let (commands, mut orders) = mpsc::channel(8);
    let volume = playout.volume();
    let session = player.serve(stream, volume, &events_tx, &mut orders);
    match playout.run(session, events, commands, closed).await {
        Ok(()) => debug!("Sendspin receiver: {peer} is done"),
        Err(e) => debug!("Sendspin receiver: {peer}: {e}"),
    }
}
