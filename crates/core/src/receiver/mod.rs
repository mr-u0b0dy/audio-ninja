// SPDX-License-Identifier: Apache-2.0

//! Receivers: ways for phones and apps to send audio to Audio Ninja.
//!
//! What the receivers share lives here: who is sending, what is playing,
//! and who wins when a second sender starts. The protocols are the
//! submodules ([`dlna`], [`raop`], [`snapcast`], [`sendspin`]). The daemon
//! runs them (`receivers` there): it owns the listening sockets and loads
//! what arrives into the engine.

pub mod announce;
pub mod dlna;
pub mod raop;
pub mod sendspin;
pub mod snapcast;
pub mod synced;

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// Who is sending.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SenderInfo {
    pub address: IpAddr,
    /// What the sender calls itself, when it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// What a sender said about the track.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TrackInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

/// What happens when a sender starts while something is playing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverPolicy {
    /// The new sender takes over, whatever was playing.
    #[default]
    LastWins,
    /// The new sender is refused until what plays is paused, stopped or
    /// over.
    KeepPlaying,
}

/// Whether `ip` is on this computer or its local network: loopback,
/// private (RFC 1918, IPv6 unique local) or link-local.
pub fn is_local_network(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// Whether `ip` is this computer: its loopback, or an address of one of
/// its interfaces.
pub fn is_this_computer(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    ip.is_loopback()
        || if_addrs::get_if_addrs()
            .unwrap_or_default()
            .iter()
            .any(|i| i.ip() == ip)
}

/// Whether audio at `target` may be fetched because `sender` said so. A
/// sender elsewhere must not make this computer fetch from itself (its
/// loopback-only services) or from link-local addresses, unless the sender
/// is on those itself.
pub fn may_fetch(sender: IpAddr, target: IpAddr) -> bool {
    let (sender, target) = (sender.to_canonical(), target.to_canonical());
    if target.is_unspecified() || target.is_multicast() {
        return false;
    }
    let link_local = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => v4.is_link_local() || v4.is_broadcast(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    if target.is_loopback() {
        return sender.is_loopback();
    }
    !link_local(target) || link_local(sender)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn test_local_network() {
        for a in [
            "127.0.0.1",
            "192.168.1.9",
            "10.1.2.3",
            "172.16.0.1",
            "169.254.3.4",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.1.9",
        ] {
            assert!(is_local_network(ip(a)), "{a}");
        }
        for a in ["8.8.8.8", "172.32.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!is_local_network(ip(a)), "{a}");
        }
    }

    #[test]
    fn test_what_a_sender_may_have_fetched() {
        let phone = ip("192.168.1.9");
        assert!(may_fetch(phone, phone));
        assert!(may_fetch(phone, ip("192.168.1.50")), "a media server");
        assert!(may_fetch(phone, ip("203.0.113.5")), "internet radio");
        for bad in [
            "127.0.0.1",
            "127.8.8.8",
            "::1",
            "::ffff:127.0.0.1",
            "0.0.0.0",
            "::",
            "169.254.169.254",
            "fe80::1",
            "239.1.1.1",
        ] {
            assert!(!may_fetch(phone, ip(bad)), "{bad}");
        }
        assert!(may_fetch(ip("127.0.0.1"), ip("127.0.0.1")));
        assert!(may_fetch(ip("169.254.1.1"), ip("169.254.1.1")));
        assert!(!may_fetch(ip("127.0.0.1"), ip("0.0.0.0")));
    }
}
