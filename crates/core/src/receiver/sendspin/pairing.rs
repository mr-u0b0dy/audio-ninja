// SPDX-License-Identifier: Apache-2.0

//! Pairing on the player's side: the window that its user opens, and one
//! attempt of a server. The specification's "Pairing" section.
//!
//! The player shows a six-digit code, and only while the window is open:
//! nothing a server can do opens it. Its token works at any time, as
//! whoever has it was given it.

use std::sync::{Mutex, MutexGuard};

use serde_json::{json, Value};
use tokio::time::Instant;

use crate::sink::sendspin::cpace::{Keys, Role};
use crate::sink::sendspin::pairing::{
    self, Sealed, ATTEMPT_TIMEOUT, METHOD_DYNAMIC, METHOD_TOKEN, ROUND_LIMIT, WINDOW,
};
use crate::sink::sendspin::proto;

/// What the user is told about pairing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Servers may pair now.
    pub open: bool,
    /// The code to type into the server, once one has asked for it.
    pub code: Option<String>,
    /// How often a wrong code was typed in this attempt.
    pub wrong_codes: u32,
    /// The server that waits for the window to open.
    pub waiting: Option<String>,
    /// The server that was paired last while this process runs.
    pub paired: Option<String>,
}

#[derive(Default)]
struct State {
    /// Until when the window is open.
    until: Option<Instant>,
    /// The connection that made the first attempt in the window.
    owner: Option<u64>,
    rounds: u32,
    /// Bumped when the user cancels.
    cancels: u64,
    /// The connection whose attempt the window let in, while it goes on.
    attempt: Option<u64>,
    code: Option<String>,
    wrong_codes: u32,
    /// Connections that wait for the window, and their servers' names.
    waiting: Vec<(u64, String)>,
    paired: Option<String>,
}

impl State {
    fn is_open(&self) -> bool {
        self.until.is_some_and(|t| Instant::now() < t)
    }

    fn end_attempt(&mut self, conn: u64) {
        if self.attempt == Some(conn) {
            self.attempt = None;
            self.code = None;
            self.wrong_codes = 0;
        }
    }
}

/// The pairing window of a player, which all its connections share.
#[derive(Default)]
pub struct Window(Mutex<State>);

impl Window {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The user wants to pair: open the window anew.
    pub fn open(&self) {
        let mut s = self.lock();
        s.until = Some(Instant::now() + WINDOW);
        s.owner = s.attempt;
        s.rounds = 0;
        s.paired = None;
    }

    /// The user does not want to pair any more.
    pub fn cancel(&self) {
        let mut s = self.lock();
        s.until = None;
        s.cancels += 1;
    }

    pub fn status(&self) -> Status {
        let s = self.lock();
        Status {
            open: s.is_open(),
            code: s.code.clone(),
            wrong_codes: s.wrong_codes,
            waiting: s.waiting.first().map(|(_, name)| name.clone()),
            paired: s.paired.clone(),
        }
    }

    /// Whether what servers play and show is held back, so that no code
    /// but the player's own is seen or heard.
    pub fn holds(&self) -> bool {
        let s = self.lock();
        s.attempt.is_some() || s.is_open()
    }

    /// Let connection `conn` start an attempt, if the window is open to it.
    fn admit(&self, conn: u64) -> bool {
        let mut s = self.lock();
        let free = s.is_open()
            && s.owner.is_none_or(|o| o == conn)
            && s.attempt.is_none()
            && s.rounds < ROUND_LIMIT;
        if free {
            s.owner = Some(conn);
            s.attempt = Some(conn);
            s.waiting.retain(|(c, _)| *c != conn);
        }
        free
    }

    fn wait(&self, conn: u64, server: &str) {
        let mut s = self.lock();
        if !s.waiting.iter().any(|(c, _)| *c == conn) {
            s.waiting.push((conn, server.to_string()));
        }
    }

    /// Show `code`, in a new round of the attempt.
    fn show(&self, code: &str, round: u32) {
        let mut s = self.lock();
        s.rounds += 1;
        s.code = Some(code.to_string());
        s.wrong_codes = round - 1;
    }

    fn may_retry(&self) -> bool {
        self.lock().rounds < ROUND_LIMIT
    }

    /// `conn` is not pairing any more.
    pub fn leave(&self, conn: u64) {
        let mut s = self.lock();
        s.end_attempt(conn);
        s.waiting.retain(|(c, _)| *c != conn);
    }

    /// `conn` has ended: another may use the window.
    pub fn gone(&self, conn: u64) {
        self.leave(conn);
        let mut s = self.lock();
        if s.owner == Some(conn) {
            s.owner = None;
        }
    }

    /// `conn`'s server is paired.
    pub fn done(&self, conn: u64, server: &str) {
        let mut s = self.lock();
        s.end_attempt(conn);
        // Another server that pairs just now may go on.
        s.until = None;
        s.paired = Some(server.to_string());
    }
}

/// The pairing methods the player offers, as `client/hello` lists them.
pub fn methods() -> Value {
    json!({
        METHOD_TOKEN: {},
        METHOD_DYNAMIC: { "out_channels": ["display"], "formats": ["digits"] },
    })
}

/// What the connection that pairs gives each step.
pub struct Link<'a> {
    pub conn: u64,
    pub window: &'a Window,
    pub suite: &'static str,
    /// The handshake hash.
    pub hash: &'a [u8],
    pub index: u32,
    pub server: &'a str,
    pub pairing_psk: [u8; 32],
}

/// Messages to send, in order.
type Send = Vec<(&'static str, Value)>;

/// What a step comes to.
#[derive(Debug)]
pub enum Outcome {
    Send(Send),
    /// The attempt is over: say why.
    Abort(&'static str),
    /// The server has kept this key: keep it too.
    Paired([u8; 32]),
    /// What no honest server sends: close the connection.
    Broken(&'static str),
}

struct Code {
    nonce: [u8; 32],
    digits: String,
    round: u32,
}

enum Step {
    /// Another round is to begin; before the first there is no code.
    Round(Option<Code>, [u8; 32]),
    /// The code is shown, and the server has not answered it yet.
    Share(Code),
    /// The keys are made; the server has to show that it has them.
    Confirm(Code, Vec<u8>, Box<Keys>),
    /// The new key is sent.
    Finish([u8; 32]),
}

struct Attempt {
    started: Instant,
    cancels: u64,
    step: Step,
}

/// Where one connection's pairing stands.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// It was called off here: what the server had already sent is dropped.
    Aborted,
    /// Waiting for the window.
    Pending,
    Attempt(Attempt),
}

/// The pairing of one connection.
#[derive(Default)]
pub struct Pairing(Stage);

fn b64_32(p: &Value, field: &str) -> Result<[u8; 32], Outcome> {
    p[field]
        .as_str()
        .and_then(proto::key_from_b64url)
        .ok_or(Outcome::Broken("a bad pairing field"))
}

fn new_psk(l: &Link) -> [u8; 32] {
    loop {
        let psk = rand::random();
        if pairing::is_fresh_psk(&psk, Some(&l.pairing_psk)) {
            return psk;
        }
    }
}

impl Pairing {
    /// Whether an attempt is under way.
    pub fn in_progress(&self) -> bool {
        matches!(self.0, Stage::Attempt(_))
    }

    /// The server went on to something else, or the connection got new
    /// keys.
    pub fn reset(&mut self, l: &Link) {
        self.0 = Stage::Idle;
        l.window.leave(l.conn);
    }

    /// Call it off from this side.
    pub fn abort(&mut self, l: &Link) {
        self.0 = Stage::Aborted;
        l.window.leave(l.conn);
    }

    /// The server's token is the player's: it gets a key at once.
    pub fn start_with_token(&mut self, l: &Link) -> Send {
        let psk = new_psk(l);
        self.0 = Stage::Attempt(Attempt {
            started: Instant::now(),
            cancels: l.window.lock().cancels,
            step: Step::Finish(psk),
        });
        vec![
            ("client/pair-init", json!({ "pairing_index": l.index })),
            (
                "client/pair-finalize",
                json!({ "long_term_psk": proto::b64url(&psk) }),
            ),
        ]
    }

    /// The server asks for a code: show one if the window is open.
    pub fn start_with_code(&mut self, l: &Link) -> Send {
        if let Some(send) = self.begin(l) {
            return send;
        }
        self.0 = Stage::Pending;
        l.window.wait(l.conn, l.server);
        vec![(
            "client/pair-pending",
            json!({
                "pairing_index": l.index,
                "message": "Open Audio Ninja, go to Settings, Play from a phone, and press Pair.",
            }),
        )]
    }

    fn begin(&mut self, l: &Link) -> Option<Send> {
        if !l.window.admit(l.conn) {
            return None;
        }
        let nonce: [u8; 32] = rand::random();
        self.0 = Stage::Attempt(Attempt {
            started: Instant::now(),
            cancels: l.window.lock().cancels,
            step: Step::Round(None, nonce),
        });
        Some(vec![(
            "client/pair-init",
            json!({
                "pairing_index": l.index,
                "commit_B": proto::b64url(&pairing::commit(&nonce)),
            }),
        )])
    }

    /// See to the window and the time.
    pub fn tick(&mut self, l: &Link) -> Option<Outcome> {
        match &self.0 {
            Stage::Pending => self.begin(l).map(Outcome::Send),
            Stage::Attempt(a) if a.started.elapsed() > ATTEMPT_TIMEOUT => {
                Some(Outcome::Abort("attempt_timeout"))
            }
            Stage::Attempt(a) if a.cancels != l.window.lock().cancels => {
                Some(Outcome::Abort("user_cancelled"))
            }
            _ => None,
        }
    }

    /// A pairing message from the server.
    pub fn on_message(&mut self, l: &Link, kind: &str, p: &Value) -> Outcome {
        const LATE: Outcome = Outcome::Send(Vec::new());
        if kind == "pair/abort" {
            if p["reason"].as_str().is_none() {
                return Outcome::Broken("pair/abort without a reason");
            }
            // One that is over already is not brought back.
            if !matches!(self.0, Stage::Idle) {
                self.abort(l);
            }
            return LATE;
        }
        let mut a = match std::mem::take(&mut self.0) {
            Stage::Attempt(a) => a,
            Stage::Aborted => {
                self.0 = Stage::Aborted;
                return LATE;
            }
            Stage::Idle | Stage::Pending => {
                return Outcome::Broken("a pairing message out of turn");
            }
        };
        match self.step(l, a.step, kind, p) {
            Ok((step, send)) => {
                a.step = step;
                self.0 = Stage::Attempt(a);
                Outcome::Send(send)
            }
            Err(outcome) => outcome,
        }
    }

    fn step(
        &mut self,
        l: &Link,
        step: Step,
        kind: &str,
        p: &Value,
    ) -> Result<(Step, Send), Outcome> {
        match (step, kind) {
            (Step::Round(code, nonce), "server/pair-init") => {
                let code = match code {
                    None => {
                        let theirs = b64_32(p, "nonce_A")?;
                        Code {
                            nonce,
                            digits: pairing::dynamic_code(l.hash, &theirs, &nonce),
                            round: 1,
                        }
                    }
                    Some(_) if !p["nonce_A"].is_null() => {
                        return Err(Outcome::Broken("a second nonce"));
                    }
                    Some(mut c) => {
                        c.round += 1;
                        c
                    }
                };
                l.window.show(&code.digits, code.round);
                Ok((Step::Share(code), Vec::new()))
            }
            (Step::Share(code), "server/pair-auth") => {
                let theirs = b64_32(p, "pake_msg_1")?;
                let sid = pairing::session_id(l.hash, l.index, code.round);
                let ours = pairing::exchange(Role::Responder, &code.digits, &sid);
                let share = proto::b64url(ours.share());
                let keys = ours
                    .finish(&theirs)
                    .ok_or(Outcome::Broken("a share of low order"))?;
                Ok((
                    Step::Confirm(code, sid, Box::new(keys)),
                    vec![("client/pair-auth", json!({ "pake_msg_2": share }))],
                ))
            }
            (Step::Confirm(code, sid, keys), "server/pair-confirm") => {
                let tag = p["server_kc"]
                    .as_str()
                    .and_then(proto::from_b64url)
                    .and_then(|t| t.try_into().ok())
                    .ok_or(Outcome::Broken("a bad pairing field"))?;
                if !keys.verify(&tag) {
                    if !l.window.may_retry() || code.round >= ROUND_LIMIT {
                        return Err(Outcome::Abort("pairing_code_mismatch"));
                    }
                    let nonce = code.nonce;
                    return Ok((
                        Step::Round(Some(code), nonce),
                        vec![("client/pair-retry", json!({}))],
                    ));
                }
                let psk = new_psk(l);
                let seal = |what, v: &[u8; 32]| {
                    proto::b64url(&pairing::seal(l.suite, what, &sid, &keys.isk, v))
                };
                Ok((
                    Step::Finish(psk),
                    vec![
                        (
                            "client/pair-confirm",
                            json!({
                                "client_kc": proto::b64url(&keys.tag()),
                                "wrapped_nonce_B": seal(Sealed::Nonce, &code.nonce),
                            }),
                        ),
                        (
                            "client/pair-finalize",
                            json!({ "wrapped_psk": seal(Sealed::Psk, &psk) }),
                        ),
                    ],
                ))
            }
            (Step::Finish(psk), "server/pair-finalize") => Err(Outcome::Paired(psk)),
            _ => Err(Outcome::Broken("a pairing message out of turn")),
        }
    }
}
