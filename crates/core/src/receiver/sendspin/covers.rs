// SPDX-License-Identifier: Apache-2.0

//! The `artwork@v1` role: the server sends the cover itself, scaled to what
//! the player asked for, so nothing has to be fetched. One channel.
//!
//! A picture is announced with its time and size, then comes in parts. It
//! is shown once it is whole and its time has come. An empty one takes the
//! cover away.

use serde_json::{json, Value};

use crate::artwork::{Artwork, MAX_BYTES};

/// Messages of channels 0 to 3. Only the first is asked for.
pub const TYPES: std::ops::RangeInclusive<u8> = 8..=11;
/// Largest message, its type included.
const MAX_MESSAGE: usize = 65_519;
/// Width and height asked for: what every server can do.
const SIDE: u32 = 512;

const CANCEL: u8 = 1;
const ANNOUNCE: u8 = 2;

/// The `artwork` object of `client/state`.
pub fn state() -> Value {
    json!({ "channels": [
        { "source": "album", "format": "jpeg", "width": SIDE, "height": SIDE },
    ]})
}

/// A picture on its way: when it is shown (server time, µs), and what has
/// come of it.
struct Transfer {
    at: i64,
    size: usize,
    received: usize,
    data: Vec<u8>,
}

/// The covers of one connection.
#[derive(Default)]
pub struct Covers {
    streaming: bool,
    transfer: Option<Transfer>,
    /// Whole, and waiting for its time.
    pending: Option<(i64, Option<Artwork>)>,
    current: Option<Artwork>,
    /// `current` has not been told yet.
    changed: bool,
}

impl Covers {
    /// `stream/start` with this `artwork` object.
    pub fn start(&mut self, p: &Value) {
        if p["channels"][0]["source"] == "album" {
            self.streaming = true;
        } else {
            self.end();
        }
    }

    /// The stream has ended: nothing is shown any more.
    pub fn end(&mut self) {
        self.streaming = false;
        self.transfer = None;
        self.pending = None;
        self.show(None);
    }

    fn show(&mut self, cover: Option<Artwork>) {
        self.changed |= self.current != cover;
        self.current = cover;
    }

    /// A message of type `kind`, one of [`TYPES`]. An error ends the
    /// connection, as the specification asks.
    pub fn on_message(&mut self, kind: u8, body: &[u8]) -> Result<(), &'static str> {
        let Some((&flags, rest)) = body.split_first() else {
            return Err("an artwork message without its flags");
        };
        if body.len() + 1 > MAX_MESSAGE {
            return Err("an artwork message that is too large");
        }
        match flags {
            0 | ANNOUNCE => {}
            CANCEL if rest.is_empty() => {}
            _ => return Err("a bad artwork message"),
        }
        let announced = rest.split_first_chunk::<8>();
        let announced = announced.and_then(|(at, size)| {
            let size = u32::from_be_bytes(size.try_into().ok()?) as usize;
            Some((i64::from_be_bytes(*at), size))
        });
        if flags == ANNOUNCE && announced.is_none() {
            return Err("a bad artwork announcement");
        }
        if !self.streaming || kind != *TYPES.start() {
            return Ok(());
        }
        match (flags, announced) {
            (CANCEL, _) => {
                self.transfer = None;
                self.pending = None;
            }
            (ANNOUNCE, Some((at, size))) => {
                if self.transfer.is_some() {
                    return Err("artwork announced before the last was whole");
                }
                self.pending = None;
                self.transfer = Some(Transfer {
                    at,
                    size,
                    received: 0,
                    data: Vec::new(),
                });
            }
            _ => {
                let Some(t) = &mut self.transfer else {
                    return Err("artwork that was not announced");
                };
                t.received += rest.len();
                if t.received > t.size {
                    return Err("more artwork than was announced");
                }
                // One too large to keep is only counted.
                if t.size <= MAX_BYTES {
                    t.data.extend_from_slice(rest);
                }
            }
        }
        if let Some(t) = self.transfer.take_if(|t| t.received == t.size) {
            self.pending = Some((t.at, Artwork::new(&t.data)));
        }
        Ok(())
    }

    /// What to show from now on, if that has changed. `later`: whether a
    /// server time is still to come.
    pub fn due(&mut self, later: impl Fn(i64) -> bool) -> Option<Option<Artwork>> {
        if let Some((_, cover)) = self.pending.take_if(|(at, _)| !later(*at)) {
            self.show(cover);
        }
        std::mem::take(&mut self.changed).then(|| self.current.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = include_bytes!("../../../tests/fixtures/cover.png");
    const KIND: u8 = 8;

    fn announce(at: i64, size: usize) -> Vec<u8> {
        let mut m = vec![ANNOUNCE];
        m.extend(at.to_be_bytes());
        m.extend((size as u32).to_be_bytes());
        m
    }

    fn part(data: &[u8]) -> Vec<u8> {
        [&[0], data].concat()
    }

    fn streaming() -> Covers {
        let mut c = Covers::default();
        c.start(&state());
        c
    }

    fn send(c: &mut Covers, at: i64, data: &[u8]) {
        c.on_message(KIND, &announce(at, data.len())).unwrap();
        for p in data.chunks(50) {
            c.on_message(KIND, &part(p)).unwrap();
        }
    }

    #[test]
    fn test_a_cover_is_shown_when_it_is_whole_and_due() {
        let mut c = streaming();
        let cover = Artwork::new(PNG);
        c.on_message(KIND, &announce(5, PNG.len())).unwrap();
        c.on_message(KIND, &part(&PNG[..60])).unwrap();
        assert_eq!(c.due(|_| false), None, "not whole");
        c.on_message(KIND, &part(&PNG[60..])).unwrap();
        assert_eq!(c.due(|at| at == 5), None, "not yet");
        assert_eq!(c.due(|_| false), Some(cover.clone()));
        assert_eq!(c.due(|_| false), None, "told once");
        // The same again changes nothing; an empty one takes it away.
        send(&mut c, 6, PNG);
        assert_eq!(c.due(|_| false), None);
        send(&mut c, 7, b"");
        assert_eq!(c.due(|_| false), Some(None));
        send(&mut c, 8, PNG);
        assert_eq!(c.due(|_| false), Some(cover));
        c.end();
        assert_eq!(c.due(|_| true), Some(None));
    }

    #[test]
    fn test_a_cancelled_or_unreadable_cover_is_not_shown() {
        let mut c = streaming();
        send(&mut c, 5, PNG);
        c.on_message(KIND, &[CANCEL]).unwrap();
        assert_eq!(c.due(|_| false), None);
        c.on_message(KIND, &announce(5, 100)).unwrap();
        c.on_message(KIND, &[CANCEL]).unwrap();
        send(&mut c, 5, b"<svg/>");
        assert_eq!(c.due(|_| false), None);
        // Too large: counted, not kept.
        c.on_message(KIND, &announce(5, MAX_BYTES + 1)).unwrap();
        c.on_message(KIND, &part(PNG)).unwrap();
        assert!(c.transfer.as_ref().unwrap().data.is_empty());
    }

    #[test]
    fn test_what_ends_the_connection() {
        for bad in [
            vec![],
            vec![3],
            vec![4],
            vec![CANCEL, 0],
            announce(0, 1)[..12].to_vec(),
            [announce(0, 1), vec![0]].concat(),
            vec![0; MAX_MESSAGE],
            part(b"not announced"),
        ] {
            assert!(streaming().on_message(KIND, &bad).is_err(), "{}", bad.len());
        }
        let mut c = streaming();
        c.on_message(KIND, &announce(0, 3)).unwrap();
        assert!(c.on_message(KIND, &announce(0, 3)).is_err());
        assert!(c.on_message(KIND, &part(b"four")).is_err());
    }

    #[test]
    fn test_nothing_is_taken_outside_a_stream() {
        let mut c = Covers::default();
        c.on_message(KIND, &part(b"stray")).unwrap();
        c.start(&json!({ "channels": [{ "source": "none" }] }));
        c.on_message(KIND, &announce(0, 0)).unwrap();
        assert_eq!(c.due(|_| false), None);
        // Another channel, which was not asked for.
        let mut c = streaming();
        c.on_message(9, &announce(0, 3)).unwrap();
        assert!(c.transfer.is_none());
    }
}
