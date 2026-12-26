// SPDX-License-Identifier: Apache-2.0

//! A connection to a Cast device: TLS, CASTV2 messages, and the heartbeat.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::{json, Value};

use super::proto::CastMessage;

pub const NS_CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
pub const NS_HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
pub const NS_RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
pub const NS_MEDIA: &str = "urn:x-cast:com.google.cast.media";
/// The device itself, as opposed to an app running on it.
pub const RECEIVER: &str = "receiver-0";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Longest wait for one write, or for the TLS handshake to move on.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// How long an answer to a request may take.
const REPLY_TIMEOUT: Duration = Duration::from_secs(10);
/// A `PING` goes out this often...
const PING_EVERY: Duration = Duration::from_secs(5);
/// ...and a device that says nothing for this long is gone.
const SILENT_AFTER: Duration = Duration::from_secs(15);

/// Accepts any certificate. Cast devices present certificates they sign
/// themselves and change every few days, with nothing to check them against,
/// so the TLS here keeps others from listening in but does not prove which
/// device answers. All it is told is a stream URL that only its own address
/// can use.
#[derive(Debug)]
struct AnyCertificate(Vec<SignatureScheme>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        // Whoever could forge this could as well present a certificate of
        // their own: see above.
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.clone()
    }
}

fn tls_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            // Marked deprecated for having no post-quantum key exchange, which
            // Cast devices would not use. The other provider, aws-lc-rs,
            // builds a large C library for it on every platform.
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let schemes = provider
                .signature_verification_algorithms
                .supported_schemes();
            let mut config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("ring has the default TLS versions")
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(AnyCertificate(schemes)))
                .with_no_client_auth();
            // An IP address is not sent as a server name anyway.
            config.enable_sni = false;
            Arc::new(config)
        })
        .clone()
}

/// An open channel to a device.
pub struct Channel {
    tls: StreamOwned<ClientConnection, TcpStream>,
    buf: Vec<u8>,
    source: String,
    last_id: i64,
    last_heard: Instant,
    last_ping: Instant,
}

impl Channel {
    /// Connect to the device at `addr` and open a virtual connection to its
    /// receiver.
    pub fn connect(addr: SocketAddr) -> Result<Self, String> {
        let open = || -> io::Result<Self> {
            let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
            tcp.set_nodelay(true)?;
            tcp.set_read_timeout(Some(IO_TIMEOUT))?;
            tcp.set_write_timeout(Some(IO_TIMEOUT))?;
            let conn = ClientConnection::new(tls_config(), ServerName::from(addr.ip()))
                .map_err(io::Error::other)?;
            let mut tls = StreamOwned::new(conn, tcp);
            while tls.conn.is_handshaking() {
                tls.conn.complete_io(&mut tls.sock)?;
            }
            let now = Instant::now();
            Ok(Self {
                tls,
                buf: Vec::new(),
                source: format!("sender-{:08x}", rand::random::<u32>()),
                last_id: 0,
                last_heard: now,
                last_ping: now,
            })
        };
        let mut ch = open().map_err(|e| format!("cannot connect to {addr}: {e}"))?;
        ch.open_virtual(RECEIVER)?;
        Ok(ch)
    }

    /// Open a virtual connection to the device or an app on it.
    pub fn open_virtual(&mut self, to: &str) -> Result<(), String> {
        self.send(to, NS_CONNECTION, &json!({ "type": "CONNECT" }))
    }

    pub fn send(&mut self, to: &str, namespace: &str, payload: &Value) -> Result<(), String> {
        let frame = CastMessage {
            source: self.source.clone(),
            destination: to.to_string(),
            namespace: namespace.to_string(),
            payload: payload.to_string(),
        }
        .frame()
        .map_err(|e| e.to_string())?;
        self.tls
            .write_all(&frame)
            .and_then(|()| self.tls.flush())
            .map_err(|e| format!("the connection broke: {e}"))
    }

    /// Send a request, an object, and return the id its answer will carry.
    pub fn request(
        &mut self,
        to: &str,
        namespace: &str,
        mut payload: Value,
    ) -> Result<i64, String> {
        self.last_id += 1;
        payload["requestId"] = json!(self.last_id);
        self.send(to, namespace, &payload)?;
        Ok(self.last_id)
    }

    /// The next message, or `None` if none comes in `wait`. Heartbeats are
    /// answered and sent along the way; an error means the connection is lost.
    pub fn recv(&mut self, wait: Duration) -> Result<Option<(CastMessage, Value)>, String> {
        let deadline = Instant::now() + wait;
        loop {
            while let Some(msg) =
                CastMessage::take_from(&mut self.buf).map_err(|e| e.to_string())?
            {
                self.last_heard = Instant::now();
                let payload: Value = serde_json::from_str(&msg.payload).unwrap_or(Value::Null);
                if msg.namespace == NS_HEARTBEAT {
                    if payload["type"] == "PING" {
                        self.send(&msg.source, NS_HEARTBEAT, &json!({ "type": "PONG" }))?;
                    }
                    continue;
                }
                if msg.namespace == NS_CONNECTION
                    && msg.source == RECEIVER
                    && payload["type"] == "CLOSE"
                {
                    return Err("the device closed the connection".into());
                }
                return Ok(Some((msg, payload)));
            }
            let now = Instant::now();
            if now.duration_since(self.last_heard) >= SILENT_AFTER {
                return Err("the device stopped answering".into());
            }
            if now.duration_since(self.last_ping) >= PING_EVERY {
                self.last_ping = now;
                self.send(RECEIVER, NS_HEARTBEAT, &json!({ "type": "PING" }))?;
            }
            let Some(left) = deadline
                .checked_duration_since(now)
                .filter(|d| !d.is_zero())
            else {
                return Ok(None);
            };
            // Rounded up: a zero timeout is refused.
            let nap = left.clamp(Duration::from_millis(1), Duration::from_secs(1));
            let _ = self.tls.sock.set_read_timeout(Some(nap));
            let mut chunk = [0u8; 4096];
            match self.tls.read(&mut chunk) {
                Ok(0) => return Err("the device closed the connection".into()),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                    return Err("the device closed the connection".into())
                }
                Err(e) => return Err(format!("the connection broke: {e}")),
            }
        }
    }

    /// The device's status: its apps and volume.
    pub fn receiver_status(&mut self) -> Result<Value, String> {
        self.ask(json!({ "type": "GET_STATUS" }))
    }

    /// Ask the device something it answers with its status.
    pub fn ask(&mut self, payload: Value) -> Result<Value, String> {
        let what = payload["type"].as_str().unwrap_or("request").to_string();
        let id = self.request(RECEIVER, NS_RECEIVER, payload)?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Some((msg, v)) = self.recv(left)? else {
                break;
            };
            if msg.namespace == NS_RECEIVER && v["requestId"] == id {
                return match v["type"].as_str() {
                    Some("RECEIVER_STATUS") => Ok(v["status"].clone()),
                    _ => Err(format!("{what} refused: {}", refusal(&v))),
                };
            }
        }
        Err(format!("no answer to {what}"))
    }
}

/// What a device says when it refuses something.
pub fn refusal(v: &Value) -> String {
    let kind = v["type"].as_str().unwrap_or("no reason given");
    match v["reason"].as_str() {
        Some(reason) => format!("{kind} ({reason})"),
        None => kind.to_string(),
    }
}
