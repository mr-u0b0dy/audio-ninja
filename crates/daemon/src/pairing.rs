// SPDX-License-Identifier: Apache-2.0

//! How a phone gets to know this daemon: what the QR code in the app's settings
//! holds, and the announcement that lets the Android app find the daemon.
//!
//! - `GET /api/v1/auth/pairing`: whether other devices can reach the API, at
//!   which addresses, and the token they need. It tells nobody more than they
//!   may have: the token check lets in only those who sent the token, and
//!   programs on this computer, which could make a new one anyway.
//! - `_audio-ninja._tcp` over mDNS: this computer's name and the API's port.
//!   Everyone on the network can read that, so the token is not in it.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

use axum::{extract::State, http::header, response::IntoResponse, routing::get, Json, Router};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use serde::Serialize;

use crate::auth::{is_loopback, ApiAuth};

/// The mDNS service type of the HTTP API. Network speakers look for
/// `_audio-ninja._udp`, which is another port.
pub const SERVICE_TYPE: &str = "_audio-ninja._tcp.local.";

/// More would make the QR code hard to scan.
const MAX_ADDRESSES: usize = 3;

/// Starts of the names of interfaces that lead to containers, virtual machines
/// or a VPN, where no phone in the room is.
const VIRTUAL: [&str; 27] = [
    "docker",
    "br-",
    "veth",
    "virbr",
    "vmnet",
    "vboxnet",
    "podman",
    "cni",
    "flannel",
    "lxc",
    "lxdbr",
    "incusbr",
    "tun",
    "tap",
    "utun",
    "wg",
    "wt",
    "ppp",
    "zt",
    "tailscale",
    "bridge",
    // Windows shows whole names.
    "vethernet",
    "virtualbox",
    "vmware",
    "zerotier",
    "wireguard",
    "openvpn",
];

#[derive(Debug, Serialize)]
pub struct Pairing {
    /// Other devices can reach the API.
    pub open: bool,
    /// Where they reach it, the likeliest first; empty if it isn't open.
    pub addresses: Vec<String>,
    /// The API token; null if it isn't open.
    pub token: Option<String>,
}

#[derive(Clone)]
struct Api {
    auth: Arc<ApiAuth>,
    listens_on: SocketAddr,
}

async fn pairing(State(api): State<Api>) -> impl IntoResponse {
    let open = !is_loopback(api.listens_on.ip());
    let answer = Pairing {
        open,
        addresses: if open {
            addresses(api.listens_on)
        } else {
            Vec::new()
        },
        token: open
            .then(|| api.auth.token().map(|t| t.to_string()))
            .flatten(),
    };
    // Browsers and phones must not write the token to a disk cache.
    ([(header::CACHE_CONTROL, "no-store")], Json(answer))
}

/// The pairing route, ready to merge into the API router.
pub fn routes<S: Clone + Send + Sync + 'static>(
    auth: Arc<ApiAuth>,
    listens_on: SocketAddr,
) -> Router<S> {
    Router::new()
        .route("/api/v1/auth/pairing", get(pairing))
        .with_state(Api { auth, listens_on })
}

/// Where other devices reach an API that listens on `listens_on`.
fn addresses(listens_on: SocketAddr) -> Vec<String> {
    let ip = listens_on.ip();
    let ips = if ip.is_unspecified() {
        let interfaces: Vec<_> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .map(|i| {
                let ip = i.ip();
                (i.name, ip)
            })
            .collect();
        choose(&interfaces, way_out())
    } else {
        vec![ip]
    };
    ips.into_iter()
        .map(|ip| format!("http://{}", SocketAddr::new(ip, listens_on.port())))
        .collect()
}

/// This computer's address on the way to the internet, which is the network a
/// phone is most likely in too. Nothing is sent.
fn way_out() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// The addresses among `interfaces` where a phone in the same home can be,
/// `first` before the others.
fn choose(interfaces: &[(String, IpAddr)], first: Option<IpAddr>) -> Vec<IpAddr> {
    let usable =
        |ip: &IpAddr| matches!(ip, IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local());
    let home = |(name, ip): &&(String, IpAddr)| {
        let name = name.to_ascii_lowercase();
        matches!(ip, IpAddr::V4(v4) if v4.is_private())
            && !VIRTUAL.iter().any(|v| name.starts_with(v))
    };
    let mut ips: Vec<IpAddr> = interfaces.iter().filter(home).map(|i| i.1).collect();
    if ips.is_empty() {
        // Better an unlikely address than none.
        ips = interfaces.iter().map(|i| i.1).filter(usable).collect();
    }
    ips.sort_by_key(|ip| (Some(*ip) != first, *ip));
    ips.dedup();
    ips.truncate(MAX_ADDRESSES);
    ips
}

/// This computer's name, for announcements.
pub fn host_name() -> String {
    ["HOSTNAME", "COMPUTERNAME"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .chain(std::fs::read_to_string("/etc/hostname").ok())
        .chain(sysinfo::System::host_name())
        .map(|h| h.trim().trim_end_matches(".local").to_string())
        .find(|h| !h.is_empty())
        .unwrap_or_else(|| "audio-ninja".into())
}

/// Announces the API over mDNS until dropped.
pub struct Announcement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Announcement {
    /// Announce the API at `listens_on` as `name`.
    pub fn start(listens_on: SocketAddr, name: &str) -> Result<Self, mdns_sd::Error> {
        let daemon = ServiceDaemon::new()?;
        let host: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let ip = listens_on.ip();
        let everywhere = ip.is_unspecified();
        let at = if everywhere {
            String::new()
        } else {
            ip.to_string()
        };
        let service = ServiceInfo::new(
            SERVICE_TYPE,
            name,
            // Not the computer's own name, which something else may announce.
            &format!("audio-ninja-{host}.local."),
            at.as_str(),
            listens_on.port(),
            &[("version", env!("CARGO_PKG_VERSION"))][..],
        )?;
        let service = if everywhere {
            service.enable_addr_auto()
        } else {
            service
        };
        if ip.is_ipv4() {
            // Nothing listens there, and some phones take the first address they get.
            daemon.disable_interface(IfKind::IPv6)?;
        }
        let fullname = service.get_fullname().to_string();
        daemon.register(service)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        // Says goodbye, so phones take it off their list at once.
        if let Ok(done) = self.daemon.unregister(&self.fullname) {
            let _ = done.recv_timeout(std::time::Duration::from_millis(500));
        }
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interfaces(list: &[(&str, &str)]) -> Vec<(String, IpAddr)> {
        list.iter()
            .map(|(name, ip)| (name.to_string(), ip.parse().unwrap()))
            .collect()
    }
    fn chosen(list: &[(&str, &str)], first: &str) -> Vec<String> {
        choose(&interfaces(list), first.parse().ok())
            .iter()
            .map(IpAddr::to_string)
            .collect()
    }

    #[test]
    fn a_phone_gets_the_home_network_and_nothing_virtual() {
        let linux = [
            ("lo", "127.0.0.1"),
            ("docker0", "172.17.0.1"),
            ("br-3f2a", "172.18.0.1"),
            ("wt0", "100.92.3.4"),
            ("tun0", "10.8.0.2"),
            ("enp3s0", "10.0.0.5"),
            ("enp3s0", "fe80::1"),
            ("wlan0", "192.168.1.20"),
        ];
        assert_eq!(chosen(&linux, "192.168.1.20"), ["192.168.1.20", "10.0.0.5"]);
        // The way out can be a VPN.
        assert_eq!(chosen(&linux, "10.8.0.2"), ["10.0.0.5", "192.168.1.20"]);
        let windows = [
            ("vEthernet (WSL)", "172.29.0.1"),
            ("VirtualBox Host-Only Network", "192.168.56.1"),
            ("Wi-Fi", "192.168.1.20"),
        ];
        assert_eq!(chosen(&windows, ""), ["192.168.1.20"]);
        // A bridge for virtual machines that the network cable is in.
        assert_eq!(chosen(&[("vmbr0", "192.168.1.9")], ""), ["192.168.1.9"]);
    }

    #[test]
    fn an_unlikely_address_is_better_than_none() {
        assert_eq!(
            chosen(&[("lo", "127.0.0.1"), ("wg0", "10.6.0.2")], ""),
            ["10.6.0.2"]
        );
        assert_eq!(
            chosen(&[("eth0", "203.0.113.7")], "203.0.113.7"),
            ["203.0.113.7"]
        );
        assert!(chosen(&[("lo", "127.0.0.1"), ("eth0", "169.254.3.4")], "").is_empty());
    }

    #[test]
    fn a_code_has_room_for_few_addresses() {
        let many: Vec<_> = (1..=9)
            .map(|n| (format!("eth{n}"), IpAddr::from([192, 168, n, 1])))
            .collect();
        let few = choose(&many, Some(IpAddr::from([192, 168, 7, 1])));
        assert_eq!(few.len(), MAX_ADDRESSES);
        assert_eq!(few[0].to_string(), "192.168.7.1");
    }

    #[test]
    fn one_address_to_listen_on_is_the_one_to_reach() {
        for (listens_on, address) in [
            ("192.168.1.20:8080", "http://192.168.1.20:8080"),
            ("[fd00::20]:9000", "http://[fd00::20]:9000"),
        ] {
            assert_eq!(addresses(listens_on.parse().unwrap()), [address]);
        }
    }
}
