// SPDX-License-Identifier: Apache-2.0

//! SSDP search for UPnP MediaRenderers (UPnP Device Architecture 1.1, §1.3).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// The SSDP multicast group and port.
pub const MULTICAST: SocketAddr =
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250)), 1900);
/// What renderers are searched by.
pub const MEDIA_RENDERER: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";
/// Seconds renderers may wait before answering.
const MX: u32 = 2;

/// A renderer's answer to a search.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub location: String,
    /// `uuid:<udn>::urn:...` or `uuid:<udn>`.
    pub usn: String,
    /// The `uuid:` part of the USN, without the prefix.
    pub udn: String,
    pub max_age: Duration,
    /// Who answered.
    pub from: IpAddr,
}

/// The M-SEARCH request.
pub fn search_request(target: SocketAddr) -> String {
    format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {target}\r\nMAN: \"ssdp:discover\"\r\nMX: {MX}\r\nST: {MEDIA_RENDERER}\r\nUSER-AGENT: AudioNinja/{} UPnP/1.1\r\n\r\n",
        env!("CARGO_PKG_VERSION")
    )
}

/// Parse a search reply (`HTTP/1.1 200 OK`) or an `ssdp:alive` NOTIFY for a
/// MediaRenderer. Anything else is `None`.
pub fn parse(datagram: &[u8], from: IpAddr) -> Option<Hit> {
    let text = std::str::from_utf8(datagram).ok()?;
    let mut lines = text.split("\r\n");
    let first = lines.next()?;
    let notify = first.starts_with("NOTIFY ");
    if !notify && !(first.starts_with("HTTP/1.1 200") || first.starts_with("HTTP/1.0 200")) {
        return None;
    }
    let (mut location, mut usn, mut target, mut nts, mut max_age) = (None, None, None, None, 1800);
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim();
        match k.trim().to_ascii_uppercase().as_str() {
            "LOCATION" => location = Some(v.to_string()),
            "USN" => usn = Some(v.to_string()),
            "ST" | "NT" => target = Some(v.to_string()),
            "NTS" => nts = Some(v.to_string()),
            "CACHE-CONTROL" => {
                if let Some(age) = v
                    .split(',')
                    .filter_map(|p| p.trim().strip_prefix("max-age"))
                    .filter_map(|p| p.trim().strip_prefix('='))
                    .find_map(|p| p.trim().parse::<u64>().ok())
                {
                    max_age = age.clamp(60, 86_400);
                }
            }
            _ => {}
        }
    }
    if notify && nts.as_deref() != Some("ssdp:alive") {
        return None;
    }
    if target.as_deref() != Some(MEDIA_RENDERER) {
        return None;
    }
    let usn = usn?;
    let udn = usn
        .strip_prefix("uuid:")?
        .split("::")
        .next()
        .filter(|u| super::valid_udn(u))?
        .to_string();
    Some(Hit {
        location: location?,
        usn,
        udn,
        max_age: Duration::from_secs(max_age),
        from,
    })
}

/// Send a search to `target` and collect answers for `wait`.
pub fn search(target: SocketAddr, wait: Duration) -> std::io::Result<Vec<Hit>> {
    let any: SocketAddr = (Ipv4Addr::UNSPECIFIED, 0).into();
    let socket = UdpSocket::bind(any)?;
    if target.ip().is_multicast() {
        let _ = socket.set_multicast_ttl_v4(2);
    }
    let req = search_request(target);
    // UDP is lossy: send twice.
    socket.send_to(req.as_bytes(), target)?;
    socket.send_to(req.as_bytes(), target)?;
    let deadline = Instant::now() + wait;
    let mut hits: Vec<Hit> = Vec::new();
    let mut buf = [0u8; 2048];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        socket.set_read_timeout(Some(left))?;
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Some(hit) = parse(&buf[..n], from.ip()) {
                    if !hits.iter().any(|h| h.udn == hit.udn) {
                        hits.push(hit);
                    }
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break
            }
            Err(e) => return Err(e),
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONOS: &str = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age = 1800\r\nEXT:\r\nLOCATION: http://192.168.1.20:1400/xml/device_description.xml\r\nSERVER: Linux UPnP/1.0 Sonos/80.1\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\nUSN: uuid:RINCON_000E58A0B1C201400_MR::urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";

    #[test]
    fn test_parses_a_search_reply() {
        let from: IpAddr = "192.168.1.20".parse().unwrap();
        let hit = parse(SONOS.as_bytes(), from).unwrap();
        assert_eq!(hit.udn, "RINCON_000E58A0B1C201400_MR");
        assert_eq!(
            hit.location,
            "http://192.168.1.20:1400/xml/device_description.xml"
        );
        assert_eq!(hit.max_age, Duration::from_secs(1800));
        assert_eq!(hit.from, from);
    }

    #[test]
    fn test_ignores_other_devices_and_byebye() {
        let from: IpAddr = "10.0.0.2".parse().unwrap();
        let server = SONOS.replace(
            "device:MediaRenderer:1\r\nUSN",
            "device:MediaServer:1\r\nUSN",
        );
        assert!(parse(server.as_bytes(), from).is_none());
        let bye = "NOTIFY * HTTP/1.1\r\nNT: urn:schemas-upnp-org:device:MediaRenderer:1\r\nNTS: ssdp:byebye\r\nUSN: uuid:abc::x\r\nLOCATION: http://10.0.0.2/d.xml\r\n\r\n";
        assert!(parse(bye.as_bytes(), from).is_none());
        let alive = bye.replace("byebye", "alive");
        assert_eq!(parse(alive.as_bytes(), from).unwrap().udn, "abc");
        assert!(parse(b"M-SEARCH * HTTP/1.1\r\n\r\n", from).is_none());
        let bad_udn = SONOS.replace("RINCON_000E58A0B1C201400_MR", "a/b");
        assert!(parse(bad_udn.as_bytes(), from).is_none());
    }

    #[test]
    fn test_request_names_the_renderer_type() {
        let r = search_request(MULTICAST);
        assert!(r.starts_with("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\n"));
        assert!(r.contains("ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n"));
        assert!(r.ends_with("\r\n\r\n"));
    }
}
