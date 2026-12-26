// SPDX-License-Identifier: Apache-2.0

//! A small MQTT 3.1.1 broker for tests: retained messages, wildcards, last
//! wills and one login. It keeps every message published to it.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::BytesMut;
use rumqttc::mqttbytes::{matches, Error, QoS};
use rumqttc::{ConnAck, ConnectReturnCode, LastWill, Packet, PubAck, Publish};
use rumqttc::{SubAck, SubscribeReasonCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc};

const MAX: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub topic: String,
    pub payload: String,
    pub retain: bool,
}

#[derive(Default)]
struct Shared {
    login: Option<(String, String)>,
    retained: BTreeMap<String, String>,
    /// The last payload on each topic, as it came.
    raw: BTreeMap<String, Vec<u8>>,
    log: Vec<Message>,
    clients: Vec<(Vec<String>, mpsc::UnboundedSender<Publish>)>,
    /// The logins tried, and the client ids.
    logins: Vec<(String, Option<(String, String)>)>,
}

impl Shared {
    fn publish(&mut self, m: Message) {
        if m.retain {
            if m.payload.is_empty() {
                self.retained.remove(&m.topic);
            } else {
                self.retained.insert(m.topic.clone(), m.payload.clone());
            }
        }
        for (filters, tx) in &self.clients {
            if filters.iter().any(|f| matches(&m.topic, f)) {
                let p = Publish::new(&m.topic, QoS::AtMostOnce, m.payload.clone());
                let _ = tx.send(p);
            }
        }
        self.log.push(m);
    }
}

pub struct MockBroker {
    pub address: SocketAddr,
    shared: Arc<Mutex<Shared>>,
    kick: broadcast::Sender<()>,
}

impl MockBroker {
    pub async fn start(login: Option<(&str, &str)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let shared = Arc::new(Mutex::new(Shared {
            login: login.map(|(u, p)| (u.into(), p.into())),
            ..Default::default()
        }));
        let (kick, _) = broadcast::channel(1);
        let (s, k) = (shared.clone(), kick.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (s, mut kicked) = (s.clone(), k.subscribe());
                tokio::spawn(async move {
                    let mut will = None;
                    let clean = tokio::select! {
                        clean = client(stream, &s, &mut will) => clean.is_some(),
                        _ = kicked.recv() => false,
                    };
                    if let (false, Some(w)) = (clean, will) {
                        s.lock().unwrap().publish(Message {
                            topic: w.topic,
                            payload: String::from_utf8_lossy(&w.message).into(),
                            retain: w.retain,
                        });
                    }
                });
            }
        });
        Self {
            address,
            shared,
            kick,
        }
    }

    /// Publish as another client would.
    pub fn publish(&self, topic: &str, payload: &str, retain: bool) {
        self.shared.lock().unwrap().publish(Message {
            topic: topic.into(),
            payload: payload.into(),
            retain,
        });
    }

    /// Break every connection off.
    pub fn kick(&self) {
        let _ = self.kick.send(());
    }

    pub fn retained(&self) -> BTreeMap<String, String> {
        self.shared.lock().unwrap().retained.clone()
    }

    pub fn raw(&self, topic: &str) -> Option<Vec<u8>> {
        self.shared.lock().unwrap().raw.get(topic).cloned()
    }

    pub fn log(&self) -> Vec<Message> {
        self.shared.lock().unwrap().log.clone()
    }

    pub fn logins(&self) -> Vec<(String, Option<(String, String)>)> {
        self.shared.lock().unwrap().logins.clone()
    }

    /// Wait until the retained message on `topic` is `payload`.
    pub async fn wait(&self, topic: &str, payload: &str) {
        let what = format!("{topic} = {payload:?}");
        self.until(&what, |b| {
            b.retained().get(topic).map(String::as_str) == Some(payload)
        })
        .await;
    }

    pub async fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..1000 {
            if done(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no {what}; retained: {:#?}", self.retained());
    }
}

/// Serve one client. `Some` if it said goodbye.
async fn client(
    mut stream: TcpStream,
    shared: &Mutex<Shared>,
    will: &mut Option<LastWill>,
) -> Option<()> {
    let mut input = BytesMut::new();
    let (tx, mut out) = mpsc::unbounded_channel::<Publish>();
    let mut me = None;
    loop {
        let packet = tokio::select! {
            p = read(&mut stream, &mut input) => p?,
            Some(p) = out.recv() => {
                write(&mut stream, Packet::Publish(p)).await?;
                continue;
            }
        };
        match packet {
            Packet::Connect(c) => {
                let login = c.login.map(|l| (l.username, l.password));
                let ok = {
                    let mut s = shared.lock().unwrap();
                    s.logins.push((c.client_id, login.clone()));
                    s.login.is_none() || s.login == login
                };
                let code = match ok {
                    true => ConnectReturnCode::Success,
                    false => ConnectReturnCode::NotAuthorized,
                };
                write(&mut stream, Packet::ConnAck(ConnAck::new(code, false))).await?;
                if !ok {
                    return None;
                }
                *will = c.last_will;
                let mut s = shared.lock().unwrap();
                me = Some(s.clients.len());
                s.clients.push((Vec::new(), tx.clone()));
            }
            Packet::Subscribe(sub) => {
                let codes = sub
                    .filters
                    .iter()
                    .map(|_| SubscribeReasonCode::Success(QoS::AtMostOnce))
                    .collect();
                write(&mut stream, Packet::SubAck(SubAck::new(sub.pkid, codes))).await?;
                let mut s = shared.lock().unwrap();
                for f in sub.filters {
                    for (topic, payload) in &s.retained {
                        if matches(topic, &f.path) {
                            let mut p = Publish::new(topic, QoS::AtMostOnce, payload.clone());
                            p.retain = true;
                            let _ = tx.send(p);
                        }
                    }
                    s.clients[me?].0.push(f.path);
                }
            }
            Packet::Publish(p) => {
                let raw = (p.topic.clone(), p.payload.to_vec());
                shared.lock().unwrap().raw.extend([raw]);
                shared.lock().unwrap().publish(Message {
                    topic: p.topic,
                    payload: String::from_utf8_lossy(&p.payload).into(),
                    retain: p.retain,
                });
                if p.qos != QoS::AtMostOnce {
                    write(&mut stream, Packet::PubAck(PubAck::new(p.pkid))).await?;
                }
            }
            Packet::PingReq => write(&mut stream, Packet::PingResp).await?,
            Packet::Disconnect => return Some(()),
            _ => {}
        }
    }
}

async fn read(stream: &mut TcpStream, input: &mut BytesMut) -> Option<Packet> {
    loop {
        match Packet::read(input, MAX) {
            Ok(p) => return Some(p),
            Err(Error::InsufficientBytes(_)) => {}
            Err(_) => return None,
        }
        if stream.read_buf(input).await.ok()? == 0 {
            return None;
        }
    }
}

async fn write(stream: &mut TcpStream, packet: Packet) -> Option<()> {
    let mut b = BytesMut::new();
    packet.write(&mut b, MAX).ok()?;
    stream.write_all(&b).await.ok()
}
