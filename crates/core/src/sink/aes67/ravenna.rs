// SPDX-License-Identifier: Apache-2.0

//! How RAVENNA equipment finds the AES67 stream: an mDNS service with the
//! subtype `_ravenna_session`, and an RTSP server that answers `DESCRIBE`
//! with the stream's SDP.
//!
//! Written from the public "RAVENNA Operating Principles" (draft 1.0) and
//! RTSP 1.0 (RFC 2326). Only the description is served: receivers then join
//! the stream's multicast group by themselves, so there is no `SETUP` or
//! `PLAY`. A receiver that stays connected is told of a new description with
//! `ANNOUNCE`.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::{interval, timeout, Instant, MissedTickBehavior};
use tracing::debug;

use super::Aes67Stream;
use crate::receiver::announce::{Announcement, Service};

/// The mDNS service type RAVENNA receivers look for.
pub const SERVICE_TYPE: &str = "_ravenna_session._sub._rtsp._tcp.local.";
/// The RTSP port unless told otherwise. RTSP's own, 554, needs special
/// rights on Linux; the announcement carries the port anyway.
pub const DEFAULT_RTSP_PORT: u16 = 8554;

/// The longest name mDNS can carry, in bytes.
const MAX_LABEL: usize = 63;
const MAX_CONNECTIONS: usize = 64;
const MAX_HEAD: usize = 8 * 1024;
/// A connection that never asked for the description is closed after this.
const IDLE: Duration = Duration::from_secs(60);
/// How often a connected receiver's description is checked for changes.
const CHECK: Duration = Duration::from_secs(1);
const SEND_TIMEOUT: Duration = Duration::from_secs(5);
const METHODS: &str = "OPTIONS, DESCRIBE";

/// The stream's name as mDNS carries it: one label, without dots.
pub fn session_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars().filter(|c| !c.is_control()) {
        // A dot would split the name in two.
        let c = if c == '.' { ' ' } else { c };
        if out.len() + c.len_utf8() > MAX_LABEL {
            break;
        }
        out.push(c);
    }
    let out = out.trim();
    if out.is_empty() {
        "Audio Ninja".to_string()
    } else {
        out.to_string()
    }
}

/// `text` for the path of a URL (RFC 3986).
fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// The opposite of [`percent_encode`]; what isn't an escape stays as it is.
fn percent_decode(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |at: usize| b.get(at).and_then(|c| (*c as char).to_digit(16));
        if let (b'%', Some(hi), Some(lo)) = (b[i], hex(i + 1), hex(i + 2)) {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where the stream's description is, for the SDP's receivers.
pub fn url(addr: SocketAddr, name: &str) -> String {
    format!(
        "rtsp://{addr}/by-name/{}",
        percent_encode(&session_name(name))
    )
}

/// Announce the stream over mDNS until the result is dropped.
pub fn announce(
    name: &str,
    source: Ipv4Addr,
    rtsp_port: u16,
) -> Result<Announcement, mdns_sd::Error> {
    let [a, b, c, d] = source.octets();
    Announcement::start(
        Service {
            kind: SERVICE_TYPE,
            instance: session_name(name),
            host: format!("audio-ninja-aes67-{a}-{b}-{c}-{d}.local."),
            properties: HashMap::new(),
        },
        source,
        rtsp_port,
    )
}

/// Whether `target`, the address in a request, is the stream's. A name that
/// mDNS numbered, such as "Audio Ninja (2)", is still the same stream.
fn is_ours(target: &str, name: &str, session_id: u64) -> bool {
    let path = match target.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("", |i| &rest[i..]),
        None => target,
    };
    let path = path.split('?').next().unwrap_or_default();
    let path = path.trim_end_matches('/');
    if let Some(asked) = path.strip_prefix("/by-name/") {
        let asked = percent_decode(asked);
        let ours = session_name(name);
        let numbered = || {
            let (base, n) = asked.strip_suffix(')')?.rsplit_once(" (")?;
            n.parse::<u32>().ok()?;
            Some(base)
        };
        // mDNS shortens a long name to fit its number.
        return asked == ours
            || asked == name
            || numbered().is_some_and(|base| {
                base == ours || (ours.len() > MAX_LABEL - 8 && ours.starts_with(base))
            });
    }
    // The operating principles write it both ways.
    ["/by-id/", "/byid/"]
        .iter()
        .filter_map(|p| path.strip_prefix(p))
        .any(|id| id == session_id.to_string())
}

/// A request's head.
#[derive(Debug, PartialEq)]
struct Request {
    method: String,
    target: String,
    version: String,
    headers: HashMap<String, String>,
}

impl Request {
    fn parse(head: &str) -> Option<Self> {
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split_whitespace();
        let (method, target, version) = (first.next()?, first.next()?, first.next()?);
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect();
        Some(Self {
            method: method.to_string(),
            target: target.to_string(),
            version: version.to_string(),
            headers,
        })
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    fn takes_sdp(&self) -> bool {
        self.header("accept").is_none_or(|a| {
            a.split(',')
                .map(|t| t.split(';').next().unwrap_or_default().trim())
                .any(|t| ["application/sdp", "application/*", "*/*"].contains(&t))
        })
    }
}

fn response(status: &str, cseq: &str, headers: &str, body: &str) -> String {
    let length = if body.is_empty() {
        String::new()
    } else {
        format!(
            "Content-Type: application/sdp\r\nContent-Length: {}\r\n",
            body.len()
        )
    };
    format!("RTSP/1.0 {status}\r\nCSeq: {cseq}\r\n{headers}{length}\r\n{body}")
}

/// One receiver's connection.
struct Connection {
    stream: Arc<Aes67Stream>,
    /// The version last described, and the address it was asked at.
    described: Option<(u64, String)>,
    /// The number of our last `ANNOUNCE`.
    cseq: u32,
}

impl Connection {
    /// The answer to `r`, and whether to close the connection after it.
    fn answer(&mut self, r: &Request) -> (String, bool) {
        let Some(cseq) = r.header("cseq").filter(|c| c.parse::<u32>().is_ok()) else {
            return ("RTSP/1.0 400 Bad Request\r\n\r\n".to_string(), true);
        };
        if r.version != "RTSP/1.0" {
            let status = "505 RTSP Version not supported";
            return (response(status, cseq, "", ""), true);
        }
        if let Some(wanted) = r.header("require") {
            let wanted = format!("Unsupported: {wanted}\r\n");
            return (
                response("551 Option not supported", cseq, &wanted, ""),
                false,
            );
        }
        let public = format!("Public: {METHODS}\r\n");
        let config = self.stream.config();
        let answer = match r.method.as_str() {
            "OPTIONS" => response("200 OK", cseq, &public, ""),
            "DESCRIBE" if !is_ours(&r.target, &config.name, self.stream.session_id()) => {
                response("404 Not Found", cseq, "", "")
            }
            "DESCRIBE" if !r.takes_sdp() => response("406 Not Acceptable", cseq, "", ""),
            "DESCRIBE" => {
                let (version, sdp) = self.stream.described();
                self.described = Some((version, r.target.clone()));
                response("200 OK", cseq, "", &sdp)
            }
            _ => response("501 Not Implemented", cseq, &public, ""),
        };
        (answer, false)
    }

    /// Tells the receiver of a description newer than the one it has.
    fn news(&mut self) -> Option<String> {
        let (had, target) = self.described.as_mut()?;
        let (version, sdp) = self.stream.described();
        if version == *had {
            return None;
        }
        *had = version;
        self.cseq += 1;
        Some(format!(
            "ANNOUNCE {target} RTSP/1.0\r\nCSeq: {}\r\nContent-Type: application/sdp\r\n\
             Content-Length: {}\r\n\r\n{sdp}",
            self.cseq,
            sdp.len()
        ))
    }

    async fn run(mut self, mut socket: TcpStream) -> io::Result<()> {
        // Finds receivers that were switched off without saying so.
        socket2::SockRef::from(&socket).set_tcp_keepalive(
            &socket2::TcpKeepalive::new()
                .with_time(IDLE)
                .with_interval(Duration::from_secs(15)),
        )?;
        let started = Instant::now();
        let mut check = interval(CHECK);
        check.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut buf: Vec<u8> = Vec::new();
        // What is left of a body to throw away: we have no use for any.
        let mut skip = 0usize;
        loop {
            let drop_now = skip.min(buf.len());
            buf.drain(..drop_now);
            skip -= drop_now;
            if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..end]).into_owned();
                buf.drain(..end + 4);
                // Line breaks between messages, and answers to our ANNOUNCE.
                let head = head.trim_start_matches("\r\n");
                if head.is_empty() {
                    continue;
                }
                let request = Request::parse(head);
                let length = request.as_ref().and_then(|r| r.header("content-length"));
                skip = length.and_then(|l| l.parse().ok()).unwrap_or(0);
                if head.starts_with("RTSP/") {
                    continue;
                }
                let (answer, close) = match &request {
                    Some(r) => self.answer(r),
                    None => ("RTSP/1.0 400 Bad Request\r\n\r\n".to_string(), true),
                };
                send(&mut socket, &answer).await?;
                if close {
                    return Ok(());
                }
                continue;
            }
            if buf.len() > MAX_HEAD {
                return Ok(());
            }
            tokio::select! {
                read = socket.read_buf(&mut buf) => {
                    if read? == 0 {
                        return Ok(());
                    }
                }
                _ = check.tick() => {
                    if let Some(news) = self.news() {
                        send(&mut socket, &news).await?;
                    }
                    if self.described.is_none() && started.elapsed() > IDLE {
                        return Ok(());
                    }
                }
            }
        }
    }
}

async fn send(socket: &mut TcpStream, text: &str) -> io::Result<()> {
    timeout(SEND_TIMEOUT, socket.write_all(text.as_bytes()))
        .await
        .map_err(|_| io::ErrorKind::TimedOut)?
}

/// Serve the description of `stream` over RTSP until the task is dropped.
pub async fn serve(listener: TcpListener, stream: Arc<Aes67Stream>) {
    let free = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let permit = free.clone().acquire_owned().await;
        let (socket, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                debug!("RTSP: cannot accept a connection: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let connection = Connection {
            stream: stream.clone(),
            described: None,
            cseq: 0,
        };
        tokio::spawn(async move {
            if let Err(e) = connection.run(socket).await {
                debug!("RTSP connection from {peer} ended: {e}");
            }
            drop(permit);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_name_is_one_mdns_label() {
        assert_eq!(session_name("Audio Ninja"), "Audio Ninja");
        assert_eq!(session_name(" Dr. No\n"), "Dr  No");
        assert_eq!(session_name(" \t"), "Audio Ninja");
        let long = session_name(&"é".repeat(64));
        assert!(long.len() <= MAX_LABEL && long.ends_with('é'), "{long}");
    }

    #[test]
    fn test_url_round_trip() {
        let addr: SocketAddr = "192.168.1.20:8554".parse().unwrap();
        let at = url(addr, "Wohnzimmer 5.1 für uns");
        assert_eq!(
            at,
            "rtsp://192.168.1.20:8554/by-name/Wohnzimmer%205%201%20f%C3%BCr%20uns"
        );
        assert!(is_ours(&at, "Wohnzimmer 5.1 für uns", 7));
        assert_eq!(percent_decode("50%_%zz%4"), "50%_%zz%4");
    }

    #[test]
    fn test_which_addresses_are_the_stream() {
        for yes in [
            "rtsp://host:8554/by-name/Den",
            "rtsp://host/by-name/Den/",
            "/by-name/Den",
            // As mDNS renames it when two computers use one name.
            "rtsp://host/by-name/Den%20(2)",
            "rtsp://host/by-id/42",
            "rtsp://host/byid/42",
        ] {
            assert!(is_ours(yes, "Den", 42), "{yes}");
        }
        for no in [
            "rtsp://host",
            "rtsp://host/",
            "*",
            "rtsp://host/by-name/Kitchen",
            "rtsp://host/by-name/Den%20(x)",
            "rtsp://host/by-name/",
            "rtsp://host/by-id/43",
            "rtsp://host/Den",
        ] {
            assert!(!is_ours(no, "Den", 42), "{no}");
        }
        // A receiver may ask for the name in the SDP, dots and all.
        assert!(is_ours("rtsp://host/by-name/Dr.%20No", "Dr. No", 1));
        let long = "x".repeat(70);
        let shortened = format!("rtsp://host/by-name/{}%20(12)", "x".repeat(58));
        assert!(is_ours(&shortened, &long, 1));
    }
}
