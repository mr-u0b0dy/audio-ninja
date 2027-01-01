// SPDX-License-Identifier: Apache-2.0

//! What the speaker and the daemon say to each other besides audio.

use audio_ninja_proto::speaker_proto::{self as proto, Control, MediaPacket, CODECS};

const HELLO_NS: i64 = 1_000_000_000;
/// The daemon counts as there while it answered this recently.
const WELCOME_NS: i64 = 3_000_000_000;

/// Something a datagram brought.
#[derive(Debug, PartialEq)]
pub enum Event {
    Media(MediaPacket),
    /// The daemon answered, for the first time or after a silence.
    Connected,
}

pub struct Session {
    hello: Vec<u8>,
    bye: Vec<u8>,
    next_hello: i64,
    last_welcome: Option<i64>,
    timesync_port: Option<u16>,
}

impl Session {
    /// A speaker with this `id` ([`proto::valid_id`]), and the `mode` it asks for, if any. `latency_ms` is how long its
    /// output takes from being handed audio until it is heard.
    pub fn new(id: &str, name: &str, mode: Option<&str>, latency_ms: u16) -> Self {
        Self {
            hello: proto::encode_control(&Control::Hello {
                id: id.into(),
                name: name.into(),
                version: env!("CARGO_PKG_VERSION").into(),
                codecs: CODECS.map(String::from).to_vec(),
                mode: mode.map(String::from),
                facing: 0,
                latency_ms,
                battery: None,
            }),
            bye: proto::encode_control(&Control::Bye { id: id.into() }),
            next_hello: i64::MIN,
            last_welcome: None,
            timesync_port: None,
        }
    }

    /// The hello, when it is time for one.
    pub fn hello(&mut self, now: i64) -> Option<&[u8]> {
        if now < self.next_hello {
            return None;
        }
        self.next_hello = now.saturating_add(HELLO_NS);
        Some(&self.hello)
    }

    pub fn bye(&self) -> &[u8] {
        &self.bye
    }

    /// Take in a datagram from the daemon.
    pub fn receive(&mut self, datagram: &[u8], now: i64) -> Option<Event> {
        if !datagram.starts_with(&proto::MAGIC) {
            return MediaPacket::decode(datagram).ok().map(Event::Media);
        }
        let Ok(Control::Welcome { timesync_port, .. }) = proto::decode_control(datagram) else {
            return None;
        };
        let new = !self.connected(now);
        self.last_welcome = Some(now);
        self.timesync_port = Some(timesync_port);
        new.then_some(Event::Connected)
    }

    pub fn connected(&self, now: i64) -> bool {
        self.last_welcome
            .is_some_and(|t| now.saturating_sub(t) < WELCOME_NS)
    }

    /// Where the daemon's clock can be asked for the time, once it has said so.
    pub fn timesync_port(&self) -> Option<u16> {
        self.timesync_port
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000_000_000;

    #[test]
    fn test_hello_each_second_until_welcome_and_after() {
        let mut s = Session::new("esp32-a1", "Küche", Some("stereo_zone"), 30);
        let hello = s.hello(0).unwrap().to_vec();
        let Ok(Control::Hello {
            id,
            name,
            mode,
            codecs,
            latency_ms,
            ..
        }) = proto::decode_control(&hello)
        else {
            panic!("{hello:?}");
        };
        assert_eq!(
            (id.as_str(), name.as_str(), latency_ms),
            ("esp32-a1", "Küche", 30)
        );
        assert_eq!((mode.as_deref(), codecs.len()), (Some("stereo_zone"), 2));
        assert!(s.hello(S / 2).is_none());
        assert!(s.hello(S).is_some());

        assert!(!s.connected(S));
        let welcome = proto::encode_control(&Control::Welcome {
            timesync_port: 4851,
            sample_rate: None,
            mode: None,
        });
        assert_eq!(s.receive(&welcome, S), Some(Event::Connected));
        assert_eq!(s.receive(&welcome, 2 * S), None);
        assert_eq!(s.timesync_port(), Some(4851));
        assert!(s.connected(4 * S) && !s.connected(5 * S));
        assert_eq!(
            s.receive(&welcome, 9 * S),
            Some(Event::Connected),
            "it is back"
        );

        for odd in [
            &b"ANSP"[..],
            b"",
            b"ANSP\x01\x00{}",
            s.bye.clone().as_slice(),
        ] {
            assert_eq!(s.receive(odd, 9 * S), None);
        }
    }
}
