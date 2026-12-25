// SPDX-License-Identifier: Apache-2.0

//! A mock UPnP MediaRenderer for tests: answers SSDP searches on a loopback
//! UDP port, serves a Sonos-shaped device description, records SOAP calls
//! and answers them from fixtures. It can fetch the stream it is told to
//! play, like a real renderer.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use audio_ninja::sink::dlna::xml;

pub const UDN: &str = "RINCON_000E58A0B1C201400_MR";
const DESCRIPTION: &str = include_str!("../fixtures/dlna/sonos-description.xml");
const PROTOCOL_INFO: &str = include_str!("../fixtures/dlna/protocol-info-response.xml");
const ERROR_705: &str = include_str!("../fixtures/dlna/upnp-error-705.xml");

#[derive(Clone, Debug)]
pub struct Call {
    pub path: String,
    pub action: String,
    pub body: String,
}

impl Call {
    /// An argument of the call, unescaped.
    pub fn arg(&self, name: &str) -> Option<String> {
        xml::parse(&self.body).ok()?.find(name).map(|e| e.text())
    }
}

#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Refuse the first SetAVTransportURI with UPnP error 705.
    pub fail_first_set: bool,
    /// Fetch the stream after Play, keeping this many bytes of body.
    pub fetch_bytes: usize,
}

#[derive(Default)]
struct State {
    calls: Mutex<Vec<Call>>,
    volume: Mutex<u8>,
    failed_once: AtomicBool,
    fetched: Mutex<Vec<u8>>,
    fetch_status: Mutex<Option<String>>,
    fetches: AtomicUsize,
}

pub struct MockRenderer {
    pub http: SocketAddr,
    pub ssdp: SocketAddr,
    state: Arc<State>,
}

impl MockRenderer {
    pub fn start(opts: Options) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let http = listener.local_addr().unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let ssdp = udp.local_addr().unwrap();
        let state = Arc::new(State {
            volume: Mutex::new(25),
            ..Default::default()
        });
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while let Ok((n, from)) = udp.recv_from(&mut buf) {
                let req = String::from_utf8_lossy(&buf[..n]);
                if req.starts_with("M-SEARCH") && req.contains("device:MediaRenderer:1") {
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age = 1800\r\nEXT:\r\n\
LOCATION: http://{http}/xml/device_description.xml\r\nSERVER: Linux UPnP/1.0 Sonos/80.1\r\n\
ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\
USN: uuid:{UDN}::urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n"
                    );
                    let _ = udp.send_to(reply.as_bytes(), from);
                }
            }
        });
        let st = state.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let st = st.clone();
                std::thread::spawn(move || serve(conn, &st, opts));
            }
        });
        Self { http, ssdp, state }
    }

    pub fn calls(&self) -> Vec<Call> {
        self.state.calls.lock().unwrap().clone()
    }

    pub fn actions(&self) -> Vec<String> {
        self.calls().into_iter().map(|c| c.action).collect()
    }

    pub fn count(&self, action: &str) -> usize {
        self.actions().iter().filter(|a| *a == action).count()
    }

    /// Wait until `action` has been called `n` times; the last such call.
    pub fn wait_for(&self, action: &str, n: usize, timeout: Duration) -> Option<Call> {
        let deadline = Instant::now() + timeout;
        loop {
            let calls: Vec<Call> = self
                .calls()
                .into_iter()
                .filter(|c| c.action == action)
                .collect();
            if calls.len() >= n {
                return calls.last().cloned();
            }
            if Instant::now() > deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn volume(&self) -> u8 {
        *self.state.volume.lock().unwrap()
    }

    /// The stream body fetched so far, and the reply's status line.
    pub fn fetched(&self) -> (Vec<u8>, Option<String>) {
        (
            self.state.fetched.lock().unwrap().clone(),
            self.state.fetch_status.lock().unwrap().clone(),
        )
    }

    pub fn fetches(&self) -> usize {
        self.state.fetches.load(Ordering::Acquire)
    }
}

fn read_request(conn: &mut TcpStream) -> Option<(String, String, String, String)> {
    conn.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let head_end = loop {
        let n = conn.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let (method, path) = (first.next()?.to_string(), first.next()?.to_string());
    let mut len = 0;
    let mut soap_action = String::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("soapaction") {
                soap_action = v.trim().trim_matches('"').to_string();
            }
        }
    }
    let mut body = raw[head_end + 4..].to_vec();
    while body.len() < len {
        let n = conn.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    let action = soap_action.rsplit('#').next().unwrap_or("").to_string();
    Some((
        method,
        path,
        action,
        String::from_utf8_lossy(&body).into_owned(),
    ))
}

fn respond(conn: &mut TcpStream, status: &str, body: &str) {
    let _ = conn.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
}

fn envelope(service: &str, action: &str, inner: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>\
<u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:{service}:1\">{inner}</u:{action}Response></s:Body></s:Envelope>"
    )
}

fn serve(mut conn: TcpStream, st: &Arc<State>, opts: Options) {
    let Some((method, path, action, body)) = read_request(&mut conn) else {
        return;
    };
    if method == "GET" && path == "/xml/device_description.xml" {
        return respond(&mut conn, "200 OK", DESCRIPTION);
    }
    if method != "POST" {
        return respond(&mut conn, "404 Not Found", "");
    }
    let call = Call {
        path: path.clone(),
        action: action.clone(),
        body,
    };
    st.calls.lock().unwrap().push(call.clone());
    match (path.as_str(), action.as_str()) {
        ("/MediaRenderer/ConnectionManager/Control", "GetProtocolInfo") => {
            respond(&mut conn, "200 OK", PROTOCOL_INFO)
        }
        ("/MediaRenderer/AVTransport/Control", "SetAVTransportURI") => {
            if opts.fail_first_set && !st.failed_once.swap(true, Ordering::AcqRel) {
                return respond(&mut conn, "500 Internal Server Error", ERROR_705);
            }
            respond(&mut conn, "200 OK", &envelope("AVTransport", &action, ""))
        }
        ("/MediaRenderer/AVTransport/Control", "Play") => {
            respond(&mut conn, "200 OK", &envelope("AVTransport", &action, ""));
            if opts.fetch_bytes > 0 {
                let uri = st
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .rev()
                    .find(|c| c.action == "SetAVTransportURI")
                    .and_then(|c| c.arg("CurrentURI"));
                if let Some(uri) = uri {
                    let st = st.clone();
                    std::thread::spawn(move || fetch(&uri, &st, opts.fetch_bytes));
                }
            }
        }
        ("/MediaRenderer/AVTransport/Control", "Stop") => {
            respond(&mut conn, "200 OK", &envelope("AVTransport", &action, ""))
        }
        ("/MediaRenderer/RenderingControl/Control", "GetVolume") => {
            let v = *st.volume.lock().unwrap();
            respond(
                &mut conn,
                "200 OK",
                &envelope(
                    "RenderingControl",
                    &action,
                    &format!("<CurrentVolume>{v}</CurrentVolume>"),
                ),
            )
        }
        ("/MediaRenderer/RenderingControl/Control", "SetVolume") => {
            if let Some(v) = call.arg("DesiredVolume").and_then(|v| v.parse().ok()) {
                *st.volume.lock().unwrap() = v;
            }
            respond(
                &mut conn,
                "200 OK",
                &envelope("RenderingControl", &action, ""),
            )
        }
        _ => respond(&mut conn, "500 Internal Server Error", ERROR_705),
    }
}

/// GET the stream as a renderer would and keep `want` bytes of its body.
fn fetch(uri: &str, st: &State, want: usize) {
    st.fetches.fetch_add(1, Ordering::AcqRel);
    let rest = uri.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_at(rest.find('/').unwrap());
    let Ok(mut conn) = TcpStream::connect(host) else {
        *st.fetch_status.lock().unwrap() = Some("connect failed".into());
        return;
    };
    conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let _ = conn.write_all(
        format!("GET {path} HTTP/1.0\r\nHost: {host}\r\ntransferMode.dlna.org: Streaming\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    );
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    let mut body_at = None;
    while let Ok(n) = conn.read(&mut buf) {
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if body_at.is_none() {
            if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&raw[..i]).into_owned();
                *st.fetch_status.lock().unwrap() = head.lines().next().map(str::to_string);
                body_at = Some(i + 4);
            }
        }
        if let Some(at) = body_at {
            if raw.len() - at >= want {
                break;
            }
        }
    }
    if let Some(at) = body_at {
        *st.fetched.lock().unwrap() = raw[at..].to_vec();
    }
}
