// SPDX-License-Identifier: Apache-2.0

//! A small blocking HTTP/1.1 client for talking to renderers on the local
//! network (device descriptions and SOAP), and the SOAP calls themselves.
//! Plain `http://` only: UPnP devices do not use TLS.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use thiserror::Error;

use super::xml::{self, Element};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// Largest reply body read.
const MAX_BODY: usize = xml::MAX_LEN;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum HttpError {
    #[error("bad URL {0:?}")]
    BadUrl(String),
    #[error("{0}")]
    Io(String),
    #[error("bad HTTP reply: {0}")]
    BadReply(&'static str),
    #[error("HTTP {0}")]
    Status(u16),
    #[error("UPnP error {code}: {description}")]
    Upnp { code: u32, description: String },
    #[error("{0}")]
    Xml(String),
}

impl From<std::io::Error> for HttpError {
    fn from(e: std::io::Error) -> Self {
        HttpError::Io(e.to_string())
    }
}

/// An `http://host[:port]/path` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    /// Path and query, starting with `/`.
    pub path: String,
}

impl Url {
    pub fn parse(s: &str) -> Result<Self, HttpError> {
        let bad = || HttpError::BadUrl(s.to_string());
        let rest = s
            .strip_prefix("http://")
            .or_else(|| s.strip_prefix("HTTP://"))
            .ok_or_else(bad)?;
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        if authority.contains('@') || authority.is_empty() {
            return Err(bad());
        }
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let end = v6.find(']').ok_or_else(bad)?;
            let port = match &v6[end + 1..] {
                "" => 80,
                p => p
                    .strip_prefix(':')
                    .ok_or_else(bad)?
                    .parse()
                    .map_err(|_| bad())?,
            };
            (v6[..end].to_string(), port)
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h.to_string(), p.parse().map_err(|_| bad())?),
                None => (authority.to_string(), 80),
            }
        };
        if host.is_empty() || path.bytes().any(|b| b.is_ascii_control() || b == b' ') {
            return Err(bad());
        }
        Ok(Self {
            host,
            port,
            path: path.to_string(),
        })
    }

    /// The host as an IP address, if it is one.
    pub fn ip(&self) -> Option<IpAddr> {
        self.host.parse().ok()
    }

    fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == 80 {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    /// Resolve `reference` (absolute, or relative to this URL) to a full URL.
    pub fn join(&self, reference: &str) -> Result<Url, HttpError> {
        if reference.starts_with("http://") || reference.starts_with("HTTP://") {
            return Url::parse(reference);
        }
        let path = if reference.starts_with('/') {
            reference.to_string()
        } else {
            let base = self.path.split('?').next().unwrap_or("/");
            let dir = &base[..base.rfind('/').map_or(0, |i| i + 1)];
            format!("{}{reference}", if dir.is_empty() { "/" } else { dir })
        };
        Url::parse(&format!("http://{}{path}", self.host_header()))
    }
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "http://{}{}", self.host_header(), self.path)
    }
}

pub struct Reply {
    pub status: u16,
    pub body: String,
}

/// Send one request and read the whole reply.
pub fn request(
    method: &str,
    url: &Url,
    headers: &[(&str, &str)],
    body: &str,
) -> Result<Reply, HttpError> {
    let addr: SocketAddr = (url.host.as_str(), url.port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| HttpError::Io(format!("cannot resolve {}", url.host)))?;
    let mut tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
    tcp.set_read_timeout(Some(IO_TIMEOUT))?;
    tcp.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut req = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nUser-Agent: AudioNinja/{} UPnP/1.0 DLNADOC/1.50\r\n",
        url.path,
        url.host_header(),
        env!("CARGO_PKG_VERSION"),
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() || method == "POST" {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    req.push_str(body);
    tcp.write_all(req.as_bytes())?;

    let mut raw = Vec::new();
    (&mut tcp)
        .take((MAX_BODY + 16 * 1024) as u64)
        .read_to_end(&mut raw)?;
    parse_reply(&raw)
}

/// Parse a whole HTTP reply (status, headers, body by length or chunks).
pub fn parse_reply(raw: &[u8]) -> Result<Reply, HttpError> {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(HttpError::BadReply("no end of headers"))?;
    let head = std::str::from_utf8(&raw[..head_end]).map_err(|_| HttpError::BadReply("headers"))?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let mut parts = status_line.split_whitespace();
    if !parts.next().is_some_and(|v| v.starts_with("HTTP/1.")) {
        return Err(HttpError::BadReply("status line"));
    }
    let status: u16 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(HttpError::BadReply("status code"))?;
    let mut chunked = false;
    let mut length = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim(), v.trim());
            if k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            } else if k.eq_ignore_ascii_case("content-length") {
                length = v.parse::<usize>().ok();
            }
        }
    }
    let mut body = &raw[head_end + 4..];
    let decoded;
    if chunked {
        decoded = dechunk(body)?;
        body = &decoded;
    } else if let Some(n) = length {
        body = &body[..n.min(body.len())];
    }
    if body.len() > MAX_BODY {
        return Err(HttpError::BadReply("body too large"));
    }
    Ok(Reply {
        status,
        body: String::from_utf8_lossy(body).into_owned(),
    })
}

fn dechunk(mut b: &[u8]) -> Result<Vec<u8>, HttpError> {
    let mut out = Vec::new();
    loop {
        let eol = b
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or(HttpError::BadReply("chunk size"))?;
        let size_s =
            std::str::from_utf8(&b[..eol]).map_err(|_| HttpError::BadReply("chunk size"))?;
        let size = usize::from_str_radix(size_s.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| HttpError::BadReply("chunk size"))?;
        b = &b[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        if b.len() < size || out.len() + size > MAX_BODY {
            return Err(HttpError::BadReply("short chunk"));
        }
        out.extend_from_slice(&b[..size]);
        b = b.get(size + 2..).unwrap_or(&[]);
    }
}

/// GET a document and parse it as XML.
pub fn get_xml(url: &Url) -> Result<Element, HttpError> {
    let reply = request("GET", url, &[], "")?;
    if reply.status != 200 {
        return Err(HttpError::Status(reply.status));
    }
    xml::parse(&reply.body).map_err(|e| HttpError::Xml(e.to_string()))
}

/// The SOAP envelope for `action` on `service_type`.
pub fn soap_envelope(service_type: &str, action: &str, args: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (k, v) in args {
        body.push_str(&format!("<{k}>{}</{k}>", xml::escape(v)));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
<s:Body><u:{action} xmlns:u=\"{service_type}\">{body}</u:{action}></s:Body></s:Envelope>"
    )
}

/// Call a UPnP action and return its response element (`<actionResponse>`).
pub fn soap_call(
    control: &Url,
    service_type: &str,
    action: &str,
    args: &[(&str, &str)],
) -> Result<Element, HttpError> {
    let body = soap_envelope(service_type, action, args);
    let soap_action = format!("\"{service_type}#{action}\"");
    let reply = request(
        "POST",
        control,
        &[
            ("Content-Type", "text/xml; charset=\"utf-8\""),
            ("SOAPAction", &soap_action),
        ],
        &body,
    )?;
    let doc = xml::parse(&reply.body).ok();
    if reply.status != 200 {
        if let Some(e) = doc.as_ref().and_then(|d| d.find("UPnPError")) {
            return Err(HttpError::Upnp {
                code: e
                    .child_text("errorCode")
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(0),
                description: e.child_text("errorDescription").unwrap_or_default(),
            });
        }
        return Err(HttpError::Status(reply.status));
    }
    let doc = doc.ok_or_else(|| HttpError::Xml("SOAP reply is not XML".into()))?;
    let name = format!("{action}Response");
    doc.find(&name)
        .cloned()
        .ok_or_else(|| HttpError::Xml(format!("no {name} in the reply")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_urls() {
        let u = Url::parse("http://192.168.1.20:1400/xml/device_description.xml").unwrap();
        assert_eq!(u.host, "192.168.1.20");
        assert_eq!(u.port, 1400);
        assert_eq!(
            u.join("/MediaRenderer/AVTransport/Control")
                .unwrap()
                .to_string(),
            "http://192.168.1.20:1400/MediaRenderer/AVTransport/Control"
        );
        assert_eq!(u.join("ctl/rc").unwrap().path, "/xml/ctl/rc");
        assert_eq!(u.join("http://10.0.0.1/x").unwrap().host, "10.0.0.1");
        let v6 = Url::parse("http://[fe80::1]:49152/d.xml").unwrap();
        assert_eq!(v6.host, "fe80::1");
        assert_eq!(v6.to_string(), "http://[fe80::1]:49152/d.xml");
        assert_eq!(Url::parse("http://h").unwrap().path, "/");
        for bad in [
            "https://h/",
            "http://u@h/",
            "http:///x",
            "http://h:x/",
            "http://h/a b",
        ] {
            assert!(Url::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn test_reply_parsing() {
        let r = parse_reply(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabcdef").unwrap();
        assert_eq!((r.status, r.body.as_str()), (200, "abc"));
        let r = parse_reply(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;x\r\nde\r\n0\r\n\r\n",
        )
        .unwrap();
        assert_eq!(r.body, "abcde");
        assert!(parse_reply(b"garbage").is_err());
        assert!(
            parse_reply(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n").is_err()
        );
    }

    #[test]
    fn test_envelope_escapes_arguments() {
        let e = soap_envelope(
            "urn:schemas-upnp-org:service:AVTransport:1",
            "Play",
            &[("A", "<&>")],
        );
        assert!(e.contains("<u:Play xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\"><A>&lt;&amp;&gt;</A></u:Play>"));
        xml::parse(&e).unwrap();
    }
}
