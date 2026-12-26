// SPDX-License-Identifier: Apache-2.0

//! Which server may use the player, when several connect. From the
//! specification's "Multiple servers (server-initiated)" section, for a
//! player that admits one connection at a time and does not pair.

use tokio::sync::watch;

/// The connection that is admitted.
struct Admitted {
    conn: u64,
    server_id: String,
    playback: bool,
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

    /// `ticket`'s server activates the connection, for playback or not.
    pub fn activate(&mut self, ticket: &Ticket, playback: bool) -> Decision {
        let took = match &mut self.admitted {
            Some(a) if a.conn == ticket.conn => {
                a.playback = playback;
                None
            }
            Some(a) => {
                let wins = if a.server_id == ticket.server_id {
                    true
                } else if !playback && !a.playback {
                    let last = self.last_playback.as_deref();
                    last == Some(&ticket.server_id)
                } else {
                    playback >= a.playback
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
                playback,
                displaced: ticket.displaced.clone(),
                ended: ticket.ended.clone(),
            });
        }
        if playback {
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
        assert!(admitted(&adm.activate(&a.ticket, true)));
        assert!(!admitted(&adm.activate(&b.ticket, false)), "idle loses");
        assert!(!*a.displaced.borrow());
        assert!(
            matches!(adm.activate(&c.ticket, true), Decision::Admitted(Some(_))),
            "the newer one wins"
        );
        assert!(*a.displaced.borrow());
        assert_eq!(adm.last_playback(), Some("c"));
        // The displaced one ends later, and changes nothing.
        adm.release(1);
        assert!(!admitted(&adm.activate(&b.ticket, false)));
        adm.release(3);
        assert!(admitted(&adm.activate(&b.ticket, false)));
    }

    #[test]
    fn test_between_idle_servers_the_last_one_that_played_wins() {
        let (a, b, c) = (conn(1, "a"), conn(2, "b"), conn(3, "c"));
        let mut adm = Admission::new(Some("b".into()));
        assert!(admitted(&adm.activate(&a.ticket, false)));
        assert!(!admitted(&adm.activate(&c.ticket, false)));
        assert!(admitted(&adm.activate(&b.ticket, false)));
        // One that is admitted may start to play, whatever it was.
        assert!(matches!(
            adm.activate(&b.ticket, true),
            Decision::Admitted(None)
        ));
        assert!(!admitted(&adm.activate(&a.ticket, false)));
    }

    #[test]
    fn test_the_same_server_again_takes_over() {
        let (old, new) = (conn(1, "a"), conn(2, "a"));
        let mut adm = Admission::default();
        adm.activate(&old.ticket, true);
        assert!(admitted(&adm.activate(&new.ticket, false)));
        assert!(*old.displaced.borrow());
    }
}
