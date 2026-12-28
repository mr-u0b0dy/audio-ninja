// SPDX-License-Identifier: Apache-2.0

//! Which server may use the player, when several connect. From the
//! specification's "Multiple servers (server-initiated)" section, for a
//! player that admits one connection at a time.

use tokio::sync::watch;

/// What a connection is for, the least important first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Purpose {
    Idle,
    Pairing,
    /// Playback, whether or not it pairs meanwhile.
    Playback,
}

/// The connection that is admitted.
struct Admitted {
    conn: u64,
    server_id: String,
    purpose: Purpose,
    /// A pairing attempt is under way: no other server takes its place.
    attempt: bool,
    /// Set to true when another connection takes its place.
    displaced: watch::Sender<bool>,
    /// Closed when it has ended.
    ended: watch::Receiver<()>,
}

/// A connection's own ends of what was admitted.
pub struct Ticket {
    pub conn: u64,
    pub server_id: String,
    pub displaced: watch::Sender<bool>,
    pub ended: watch::Receiver<()>,
}

#[derive(Debug)]
pub enum Decision {
    /// Go on. If it took another's place, wait for that one to end first.
    Admitted(Option<watch::Receiver<()>>),
    /// Say so and close.
    Rejected,
}

#[derive(Default)]
pub struct Admission {
    admitted: Option<Admitted>,
    /// The server that last had an admitted connection for playback.
    last_playback: Option<String>,
}

impl Admission {
    pub fn new(last_playback: Option<String>) -> Self {
        Self {
            admitted: None,
            last_playback,
        }
    }

    pub fn last_playback(&self) -> Option<&str> {
        self.last_playback.as_deref()
    }

    /// The connection has begun or ended a pairing attempt.
    pub fn set_attempt(&mut self, conn: u64, attempt: bool) {
        if let Some(a) = self.admitted.as_mut().filter(|a| a.conn == conn) {
            a.attempt = attempt;
        }
    }

    /// `ticket`'s server activates the connection for `purpose`.
    pub fn activate(&mut self, ticket: &Ticket, purpose: Purpose) -> Decision {
        let took = match &mut self.admitted {
            Some(a) if a.conn == ticket.conn => {
                a.purpose = purpose;
                None
            }
            Some(a) => {
                let wins = if a.server_id == ticket.server_id {
                    true
                } else if a.attempt {
                    false
                } else if (purpose, a.purpose) == (Purpose::Idle, Purpose::Idle) {
                    let last = self.last_playback.as_deref();
                    last == Some(&ticket.server_id)
                } else {
                    purpose >= a.purpose
                };
                if !wins {
                    return Decision::Rejected;
                }
                let _ = a.displaced.send(true);
                Some(a.ended.clone())
            }
            None => None,
        };
        let mine = self
            .admitted
            .as_ref()
            .is_some_and(|a| a.conn == ticket.conn);
        if !mine {
            self.admitted = Some(Admitted {
                conn: ticket.conn,
                server_id: ticket.server_id.clone(),
                purpose,
                attempt: false,
                displaced: ticket.displaced.clone(),
                ended: ticket.ended.clone(),
            });
        }
        if purpose == Purpose::Playback {
            self.last_playback = Some(ticket.server_id.clone());
        }
        Decision::Admitted(took)
    }

    /// The connection has ended.
    pub fn release(&mut self, conn: u64) {
        if self.admitted.as_ref().is_some_and(|a| a.conn == conn) {
            self.admitted = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Conn {
        ticket: Ticket,
        displaced: watch::Receiver<bool>,
        _ended: watch::Sender<()>,
    }

    fn conn(conn: u64, server: &str) -> Conn {
        let (displaced, told) = watch::channel(false);
        let (_ended, ended) = watch::channel(());
        Conn {
            ticket: Ticket {
                conn,
                server_id: server.into(),
                displaced,
                ended,
            },
            displaced: told,
            _ended,
        }
    }

    fn admitted(d: &Decision) -> bool {
        matches!(d, Decision::Admitted(_))
    }

    #[test]
    fn test_playback_wins_and_the_newest_of_equals() {
        let (a, b, c) = (conn(1, "a"), conn(2, "b"), conn(3, "c"));
        let mut adm = Admission::default();
        assert!(admitted(&adm.activate(&a.ticket, Purpose::Playback)));
        assert!(
            !admitted(&adm.activate(&b.ticket, Purpose::Idle)),
            "idle loses"
        );
        assert!(!*a.displaced.borrow());
        assert!(
            matches!(
                adm.activate(&c.ticket, Purpose::Playback),
                Decision::Admitted(Some(_))
            ),
            "the newer one wins"
        );
        assert!(*a.displaced.borrow());
        assert_eq!(adm.last_playback(), Some("c"));
        // The displaced one ends later, and changes nothing.
        adm.release(1);
        assert!(!admitted(&adm.activate(&b.ticket, Purpose::Idle)));
        adm.release(3);
        assert!(admitted(&adm.activate(&b.ticket, Purpose::Idle)));
    }

    #[test]
    fn test_between_idle_servers_the_last_one_that_played_wins() {
        let (a, b, c) = (conn(1, "a"), conn(2, "b"), conn(3, "c"));
        let mut adm = Admission::new(Some("b".into()));
        assert!(admitted(&adm.activate(&a.ticket, Purpose::Idle)));
        assert!(!admitted(&adm.activate(&c.ticket, Purpose::Idle)));
        assert!(admitted(&adm.activate(&b.ticket, Purpose::Idle)));
        // One that is admitted may start to play, whatever it was.
        assert!(matches!(
            adm.activate(&b.ticket, Purpose::Playback),
            Decision::Admitted(None)
        ));
        assert!(!admitted(&adm.activate(&a.ticket, Purpose::Idle)));
    }

    #[test]
    fn test_the_same_server_again_takes_over() {
        let (old, new) = (conn(1, "a"), conn(2, "a"));
        let mut adm = Admission::default();
        adm.activate(&old.ticket, Purpose::Playback);
        assert!(admitted(&adm.activate(&new.ticket, Purpose::Idle)));
        assert!(*old.displaced.borrow());
    }

    #[test]
    fn test_pairing_is_between_idle_and_playing() {
        let (idle, pairs, plays) = (conn(1, "a"), conn(2, "b"), conn(3, "c"));
        let mut adm = Admission::default();
        adm.activate(&idle.ticket, Purpose::Idle);
        assert!(admitted(&adm.activate(&pairs.ticket, Purpose::Pairing)));
        assert!(*idle.displaced.borrow());
        // Under way, it is not disturbed, but by its own server.
        adm.set_attempt(2, true);
        assert!(!admitted(&adm.activate(&plays.ticket, Purpose::Playback)));
        adm.set_attempt(2, false);
        assert!(admitted(&adm.activate(&plays.ticket, Purpose::Playback)));
        assert!(!admitted(&adm.activate(&pairs.ticket, Purpose::Pairing)));
        assert_eq!(adm.last_playback(), Some("c"));
        adm.set_attempt(3, true);
        let again = conn(4, "c");
        assert!(admitted(&adm.activate(&again.ticket, Purpose::Idle)));
    }
}
