// SPDX-License-Identifier: Apache-2.0

//! AirPlay 1 (RAOP, the "remote audio output protocol"), the speaker's
//! side: RTSP requests ([`rtsp`]) that set up a session ([`sdp`]), audio,
//! timing and sync packets ([`packets`]), putting them back in order
//! ([`buffer`]), when each is heard ([`timeline`]), decoding ([`audio`])
//! and what is playing ([`dmap`]). The sockets are the daemon's
//! (`receivers/raop.rs` there).
//!
//! Written from public, unofficial descriptions of the protocol (the
//! "Unofficial AirPlay Protocol Specification" and its successor at
//! openairplay.github.io), from RFC 2326 (RTSP), RFC 4566 (SDP) and
//! RFC 3550 (RTP), and by trying it against senders. No code comes from
//! another receiver.
//!
//! **Unencrypted audio only.** Senders may ask a speaker to sign a
//! challenge, or encrypt the audio for it, with a private key that Apple
//! ships inside licensed speakers. That key is Apple's and is not here, so
//! a challenge goes unanswered and an encrypted session is refused.

pub mod audio;
pub mod buffer;
pub mod dmap;
pub mod packets;
pub mod rtsp;
pub mod sdp;
pub mod timeline;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};

/// The RTSP port (TCP). Audio, control and timing use this one and the two
/// after it (UDP).
pub const DEFAULT_PORT: u16 = 49220;

/// The mDNS service type senders look for.
pub const SERVICE_TYPE: &str = "_raop._tcp.local.";

/// What the receiver calls its protocol version (`Server` and `vs`). A
/// sender compares it to pick AirPlay 1 behaviour.
pub const SERVER: &str = "AirTunes/105.1";

/// A muted volume; anything below [`MIN_VOLUME_DB`] is taken as muted.
pub const MUTED_DB: f32 = -144.0;
pub const MIN_VOLUME_DB: f32 = -30.0;

/// Longest DNS label.
const MAX_LABEL: usize = 63;

/// The device id senders know the speaker by: 12 hexadecimal digits, like
/// a MAC address, made from `identity` (a UUID). It is marked as locally
/// administered, so it is nobody's real address.
pub fn device_id(identity: &str) -> String {
    let mut digits: Vec<u8> = identity
        .bytes()
        .filter(u8::is_ascii_hexdigit)
        .take(12)
        .map(|b| b.to_ascii_uppercase())
        .collect();
    digits.resize(12, b'0');
    digits[1] = b'2';
    digits.into_iter().map(char::from).collect()
}

/// The mDNS instance name, `<device id>@<name>`, cut to what fits.
pub fn instance_name(identity: &str, name: &str) -> String {
    let mut s = format!("{}@", device_id(identity));
    for c in name.chars() {
        // A dot would split the name in two.
        let c = if c == '.' { ' ' } else { c };
        if s.len() + c.len_utf8() > MAX_LABEL {
            break;
        }
        s.push(c);
    }
    s
}

/// The TXT record: stereo 16-bit 44.1 kHz, PCM or Apple Lossless (`cn`),
/// no encryption (`et`), titles and progress but no pictures (`md`), no
/// password (`pw`), over UDP.
pub fn txt_records() -> [(&'static str, &'static str); 14] {
    [
        ("txtvers", "1"),
        ("ch", "2"),
        ("cn", "0,1"),
        ("et", "0"),
        ("md", "0,2"),
        ("sr", "44100"),
        ("ss", "16"),
        ("sv", "false"),
        ("da", "true"),
        ("pw", "false"),
        ("tp", "UDP"),
        ("vn", "65537"),
        ("vs", "105.1"),
        ("am", "AudioNinja"),
    ]
}

/// The IPv4 addresses to announce: `bind` if it is one address, or every
/// local-network address of this computer.
fn addresses(bind: Ipv4Addr) -> Vec<IpAddr> {
    if !bind.is_unspecified() {
        return vec![bind.into()];
    }
    let mut found: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.ip())
        .filter(|ip| ip.is_ipv4() && !ip.is_loopback() && super::is_local_network(*ip))
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Announces the receiver over mDNS until dropped.
pub struct Advertisement {
    daemon: mdns_sd::ServiceDaemon,
    instance: String,
    host: String,
    bind: Ipv4Addr,
    port: u16,
    announced: Vec<IpAddr>,
}

impl Advertisement {
    pub fn start(
        identity: &str,
        name: &str,
        bind: Ipv4Addr,
        port: u16,
    ) -> Result<Self, mdns_sd::Error> {
        let mut ad = Self {
            daemon: mdns_sd::ServiceDaemon::new()?,
            instance: instance_name(identity, name),
            host: format!("audio-ninja-{}.local.", device_id(identity)),
            bind,
            port,
            announced: Vec::new(),
        };
        ad.register(addresses(bind))?;
        Ok(ad)
    }

    /// Announce again if this computer's addresses have changed.
    pub fn refresh(&mut self) -> Result<(), mdns_sd::Error> {
        let now = addresses(self.bind);
        if now != self.announced {
            self.register(now)?;
        }
        Ok(())
    }

    fn register(&mut self, addresses: Vec<IpAddr>) -> Result<(), mdns_sd::Error> {
        let props: HashMap<String, String> = txt_records()
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        // Only IPv4 addresses: that is what the receiver listens on.
        self.daemon.register(mdns_sd::ServiceInfo::new(
            SERVICE_TYPE,
            &self.instance,
            &self.host,
            &addresses[..],
            self.port,
            Some(props),
        )?)?;
        self.announced = addresses;
        Ok(())
    }
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        // Says goodbye, so senders forget it at once.
        if let Ok(done) = self
            .daemon
            .unregister(&format!("{}.{SERVICE_TYPE}", self.instance))
        {
            let _ = done.recv_timeout(std::time::Duration::from_millis(500));
        }
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "119da4f2-d32d-46d7-b87a-1654e88e3f2d";

    #[test]
    fn test_device_id_looks_like_a_private_mac_address() {
        assert_eq!(device_id(ID), "129DA4F2D32D");
        assert_eq!(device_id("x"), "020000000000");
    }

    #[test]
    fn test_instance_name_fits_a_dns_label() {
        assert_eq!(instance_name(ID, "Den"), "129DA4F2D32D@Den");
        assert_eq!(instance_name(ID, "Dr. No"), "129DA4F2D32D@Dr  No");
        let long = instance_name(ID, &"é".repeat(64));
        assert!(long.len() <= 63 && long.ends_with('é'), "{long}");
    }

    #[test]
    fn test_announces_no_encryption() {
        let txt = HashMap::from(txt_records());
        assert_eq!(txt["et"], "0");
        assert_eq!(txt["cn"], "0,1");
        assert_eq!(txt["pw"], "false");
    }
}
