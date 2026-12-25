// SPDX-License-Identifier: Apache-2.0

//! Announcing the renderer with SSDP (UPnP Device Architecture 1.1, §1.2
//! and §1.3): `ssdp:alive` when it starts and every [`ANNOUNCE_INTERVAL`],
//! answers to searches, and `ssdp:byebye` when it stops.
//!
//! One thread and one socket, on UDP 1900 shared with whatever else on the
//! computer listens there. Network interfaces are looked up again every
//! [`INTERFACE_INTERVAL`], so a laptop that changes network is found again.
//! Searches from outside the local network are ignored.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use super::description::Service;
use super::DESCRIPTION_PATH;
use crate::receiver::is_local_network;
use crate::sink::dlna::ssdp::MEDIA_RENDERER;
use crate::sink::http_stream::local_ip_toward;

const PORT: u16 = 1900;
const GROUP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), PORT);
/// How long an announcement counts, in seconds.
const MAX_AGE: u32 = 1800;
/// Announced again well before it lapses, because UDP gets lost.
pub const ANNOUNCE_INTERVAL: Duration = Duration::from_secs(600);
/// How often the network interfaces are looked up again.
pub const INTERFACE_INTERVAL: Duration = Duration::from_secs(30);
/// How often the thread looks whether it should stop.
const POLL: Duration = Duration::from_millis(200);

/// What to announce, and where to listen.
#[derive(Clone, Debug)]
pub struct Config {
    /// The renderer's UDN, without `uuid:`.
    pub udn: String,
    /// Where its HTTP server listens.
    pub http: SocketAddrV4,
    /// Where to listen for searches.
    pub listen: SocketAddrV4,
    /// The multicast group to join and announce to; `None` only answers
    /// searches sent straight to `listen` (tests).
    pub group: Option<SocketAddrV4>,
}

impl Config {
    /// The usual SSDP group and port.
    pub fn new(udn: &str, http: SocketAddrV4) -> Self {
        Self {
            udn: udn.to_string(),
            http,
            listen: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT),
            group: Some(GROUP),
        }
    }
}

/// Announces the renderer until dropped.
pub struct Advertiser {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    addr: SocketAddr,
}

impl Advertiser {
    pub fn start(config: Config) -> io::Result<Self> {
        let socket = bind(config.listen)?;
        let addr = socket.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            config,
            socket,
            interfaces: Vec::new(),
        };
        let stopping = stop.clone();
        let thread = std::thread::Builder::new()
            .name("dlna-announce".into())
            .spawn(move || worker.run(&stopping))?;
        Ok(Self {
            stop,
            thread: Some(thread),
            addr,
        })
    }

    /// Where it listens for searches.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Advertiser {
    /// Says goodbye, which takes a fraction of a second.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A socket that shares its port with other SSDP listeners.
fn bind(listen: SocketAddrV4) -> io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(all(unix, not(any(target_os = "solaris", target_os = "illumos"))))]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddr::V4(listen).into())?;
    socket.set_multicast_ttl_v4(2)?;
    socket.set_read_timeout(Some(POLL))?;
    Ok(socket.into())
}

/// This computer's IPv4 addresses on its networks.
fn interfaces() -> Vec<Ipv4Addr> {
    let mut out: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
            _ => None,
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The `(NT/ST, USN)` pairs a renderer announces.
fn targets(udn: &str) -> Vec<(String, String)> {
    let uuid = format!("uuid:{udn}");
    let mut out = vec![(uuid.clone(), uuid.clone())];
    for t in ["upnp:rootdevice".to_string(), MEDIA_RENDERER.to_string()]
        .into_iter()
        .chain(Service::ALL.map(Service::service_type))
    {
        let usn = format!("{uuid}::{t}");
        out.push((t, usn));
    }
    out
}

fn server() -> String {
    format!(
        "{}/1.0 UPnP/1.1 AudioNinja/{}",
        std::env::consts::OS,
        env!("CARGO_PKG_VERSION")
    )
}

/// The search target of an `M-SEARCH`, or `None` for anything else.
fn search_target(datagram: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(datagram).ok()?;
    let mut lines = text.split("\r\n");
    if !lines.next()?.starts_with("M-SEARCH * HTTP/1.") {
        return None;
    }
    let (mut st, mut discover) = (None, false);
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim();
        match k.trim().to_ascii_uppercase().as_str() {
            "ST" => st = Some(v.to_string()),
            "MAN" => discover = v.trim_matches('"') == "ssdp:discover",
            _ => {}
        }
    }
    st.filter(|_| discover)
}

/// The answers to a search for `st`.
fn answers(udn: &str, st: &str, location: &str) -> Vec<String> {
    targets(udn)
        .into_iter()
        .filter(|(t, _)| st == "ssdp:all" || st == t)
        .map(|(t, usn)| {
            format!(
                "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age={MAX_AGE}\r\nEXT:\r\n\
LOCATION: {location}\r\nSERVER: {}\r\nST: {t}\r\nUSN: {usn}\r\nCONTENT-LENGTH: 0\r\n\r\n",
                server()
            )
        })
        .collect()
}

/// The `ssdp:alive` (with a location) or `ssdp:byebye` messages.
fn announcements(udn: &str, group: SocketAddrV4, location: Option<&str>) -> Vec<String> {
    targets(udn)
        .into_iter()
        .map(|(nt, usn)| {
            let mut m = format!("NOTIFY * HTTP/1.1\r\nHOST: {group}\r\nNT: {nt}\r\nUSN: {usn}\r\n");
            match location {
                Some(l) => m.push_str(&format!(
                    "NTS: ssdp:alive\r\nCACHE-CONTROL: max-age={MAX_AGE}\r\n\
LOCATION: {l}\r\nSERVER: {}\r\n\r\n",
                    server()
                )),
                None => m.push_str("NTS: ssdp:byebye\r\n\r\n"),
            }
            m
        })
        .collect()
}

struct Worker {
    config: Config,
    socket: UdpSocket,
    interfaces: Vec<Ipv4Addr>,
}

impl Worker {
    fn run(mut self, stop: &AtomicBool) {
        let mut announced: Option<Instant> = None;
        let mut looked: Option<Instant> = None;
        let mut buf = [0u8; 2048];
        while !stop.load(Ordering::Acquire) {
            let due = |at: Option<Instant>, every| at.is_none_or(|t| t.elapsed() >= every);
            if due(looked, INTERFACE_INTERVAL) {
                looked = Some(Instant::now());
                if self.look_up_interfaces() {
                    announced = None;
                }
            }
            if due(announced, ANNOUNCE_INTERVAL) {
                announced = Some(Instant::now());
                // Twice, because UDP gets lost.
                self.announce(true);
                self.announce(true);
            }
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) => self.answer(&buf[..n], from),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => {
                    // Windows reports a peer's closed port here.
                    debug!("DLNA announcements: {e}");
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
        self.announce(false);
    }

    /// Join the group on interfaces that are new. Whether any was.
    fn look_up_interfaces(&mut self) -> bool {
        let Some(group) = self.config.group else {
            return false;
        };
        let now: Vec<Ipv4Addr> = interfaces()
            .into_iter()
            .filter(|ip| self.config.http.ip().is_unspecified() || ip == self.config.http.ip())
            .collect();
        let mut new = false;
        for ip in &now {
            if self.interfaces.contains(ip) {
                continue;
            }
            new = true;
            if let Err(e) = self.socket.join_multicast_v4(group.ip(), ip) {
                // Two addresses on one interface join it twice.
                if e.kind() != io::ErrorKind::AddrInUse {
                    warn!("DLNA announcements on {ip}: {e}");
                }
            }
        }
        self.interfaces = now;
        new
    }

    fn location(&self, ip: Ipv4Addr) -> String {
        format!("http://{ip}:{}{DESCRIPTION_PATH}", self.config.http.port())
    }

    fn announce(&self, alive: bool) {
        let Some(group) = self.config.group else {
            return;
        };
        for ip in &self.interfaces {
            if socket2::SockRef::from(&self.socket)
                .set_multicast_if_v4(ip)
                .is_err()
            {
                continue;
            }
            let location = alive.then(|| self.location(*ip));
            for m in announcements(&self.config.udn, group, location.as_deref()) {
                if let Err(e) = self.socket.send_to(m.as_bytes(), group) {
                    debug!("DLNA announcement on {ip}: {e}");
                    break;
                }
            }
        }
    }

    fn answer(&self, datagram: &[u8], from: SocketAddr) {
        if !is_local_network(from.ip()) {
            return;
        }
        let Some(st) = search_target(datagram) else {
            return;
        };
        let http = *self.config.http.ip();
        let ip = if http.is_unspecified() {
            match local_ip_toward(from.ip()) {
                Ok(IpAddr::V4(ip)) => ip,
                _ => return,
            }
        } else if http.is_loopback() && !from.ip().is_loopback() {
            return;
        } else {
            http
        };
        for a in answers(&self.config.udn, &st, &self.location(ip)) {
            let _ = self.socket.send_to(a.as_bytes(), from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sink::dlna::ssdp;

    fn config(udn: &str) -> Config {
        Config {
            udn: udn.into(),
            http: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 49210),
            listen: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
            group: None,
        }
    }

    #[test]
    fn test_a_search_finds_it() {
        let ad = Advertiser::start(config("d3-search")).unwrap();
        let hits = ssdp::search(ad.local_addr(), Duration::from_millis(500)).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].udn, "d3-search");
        assert_eq!(
            hits[0].location,
            "http://127.0.0.1:49210/dlna/description.xml"
        );
        assert_eq!(hits[0].max_age, Duration::from_secs(1800));
    }

    #[test]
    fn test_answers_only_what_it_is() {
        let n = |st: &str| answers("u", st, "http://h/").len();
        assert_eq!(n("ssdp:all"), 6);
        for one in [
            "upnp:rootdevice",
            "uuid:u",
            MEDIA_RENDERER,
            "urn:schemas-upnp-org:service:AVTransport:1",
        ] {
            assert_eq!(n(one), 1, "{one}");
        }
        assert_eq!(n("urn:schemas-upnp-org:device:MediaServer:1"), 0);
        assert_eq!(n("uuid:other"), 0);
    }

    #[test]
    fn test_reads_searches() {
        let search = ssdp::search_request(ssdp::MULTICAST);
        assert_eq!(
            search_target(search.as_bytes()).as_deref(),
            Some(MEDIA_RENDERER)
        );
        let no_man = search.replace("ssdp:discover", "x");
        assert_eq!(search_target(no_man.as_bytes()), None);
        for m in announcements("u", GROUP, Some("http://h/")) {
            assert_eq!(
                search_target(m.as_bytes()),
                None,
                "announcements are ignored"
            );
        }
    }

    /// C1's search reads the announcements, and `byebye` is not one of
    /// them being there.
    #[test]
    fn test_announcements() {
        let from: IpAddr = "10.0.0.5".parse().unwrap();
        let read = |location| {
            announcements("u", GROUP, location)
                .iter()
                .filter_map(|m| ssdp::parse(m.as_bytes(), from))
                .collect::<Vec<_>>()
        };
        let alive = read(Some("http://10.0.0.5:49210/dlna/description.xml"));
        assert_eq!(alive.len(), 1);
        assert_eq!(alive[0].udn, "u");
        assert!(read(None).is_empty());
    }
}
