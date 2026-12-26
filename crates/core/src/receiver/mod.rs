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

/// Whether `ip` is on the public internet, rather than on this computer, a
/// local network or a private one laid over it (RFC 6598, which VPNs use).
fn is_public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(is_local_network(ip) || a == 0 || (a == 100 && (64..128).contains(&b)) || a >= 224)
        }
        // Global unicast, without 6to4: that names an IPv4 address.
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            (0x2000..0x4000).contains(&first) && first != 0x2002
        }
    }
}

/// Whether a cover at `target` may be fetched because `sender` said so.
/// Less than the audio ([`may_fetch`]), which people chose to play: only
/// from the sender, the public internet, or the host the audio is on
/// (`with_audio`), and so from nothing else on the local network.
pub fn may_fetch_cover(sender: IpAddr, target: IpAddr, with_audio: bool) -> bool {
    may_fetch(sender, target)
        && (with_audio || is_public(target) || target.to_canonical() == sender.to_canonical())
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

    #[test]
    fn test_where_a_cover_may_come_from() {
        let phone = ip("192.168.1.9");
        for good in [
            "192.168.1.9",
            "::ffff:192.168.1.9",
            "203.0.113.5",
            "2606:4700::1",
        ] {
            assert!(may_fetch_cover(phone, ip(good), false), "{good}");
        }
        for bad in [
            "192.168.1.1",
            "10.0.0.1",
            "100.64.0.1",
            "0.1.2.3",
            "240.0.0.1",
            "fd00::1",
            "::ffff:10.0.0.1",
            "2002:c0a8:101::1",
            "64:ff9b::c0a8:101",
            "127.0.0.1",
            "169.254.169.254",
        ] {
            assert!(!may_fetch_cover(phone, ip(bad), false), "{bad}");
        }
        // The media server the audio comes from, but never this computer.
        assert!(may_fetch_cover(phone, ip("192.168.1.50"), true));
        assert!(!may_fetch_cover(phone, ip("127.0.0.1"), true));
    }
}
