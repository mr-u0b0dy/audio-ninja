// SPDX-License-Identifier: Apache-2.0

//! Pairing on the server's side: one player's attempt, which the operator
//! starts and gives the player's token or code. The specification's
//! "Pairing" section.

use serde_json::{json, Value};
use tokio::time::Instant;

use super::cpace::{Exchange, Keys, Role};
use super::pairing::{
    self, Sealed, ATTEMPT_TIMEOUT, DYNAMIC_DIGITS, METHOD_DYNAMIC, METHOD_STATIC, METHOD_TOKEN,
    ROUND_LIMIT, STATIC_DIGITS, WINDOW,
};
use super::proto;

/// How the operator pairs a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Token,
    /// The player makes a code for the occasion, and shows or speaks it.
    DynamicCode,
    /// A code that is always the player's.
    StaticCode,
}

/// How the pairing of a player is going, for the operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The player has not answered yet, or waits for something to be done
    /// on it: what, in its own words.
    Waiting {
        message: Option<String>,
    },
    /// The operator types the code.
    EnterCode {
        digits: usize,
        dynamic: bool,
        wrong_codes: u32,
    },
    Checking,
    /// It did not work: why.
    Failed(String),
}

/// The pairing methods a player offers, of those that the server's
/// operator can use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Methods {
    pub token: bool,
    pub dynamic_code: bool,
    pub static_code: bool,
}

impl Methods {
    /// From `supported_pair_methods`. What is not known is left out.
    pub fn parse(p: &Value) -> Self {
        let dynamic = &p[METHOD_DYNAMIC];
        let has = |list: &Value, known: &[&str]| {
            list.as_array().is_some_and(|l| {
                l.iter()
                    .any(|v| v.as_str().is_some_and(|v| known.contains(&v)))
            })
        };
        Self {
            token: p[METHOD_TOKEN].is_object(),
            dynamic_code: has(&dynamic["formats"], &["digits"])
                && has(&dynamic["out_channels"], &["display", "speaker"]),
            static_code: p[METHOD_STATIC].is_object(),
        }
    }

    /// The method for pairing with a code. One made for the occasion is
    /// the better one.
    pub fn code(&self) -> Option<Method> {
        if self.dynamic_code {
            Some(Method::DynamicCode)
        } else {
            self.static_code.then_some(Method::StaticCode)
        }
    }
}

impl Method {
    /// The `pairing` object of `server/activate`.
    pub fn activation(self) -> Value {
        match self {
            Method::Token => json!({ "method": METHOD_TOKEN }),
            Method::DynamicCode => json!({ "method": METHOD_DYNAMIC, "format": "digits" }),
            Method::StaticCode => json!({ "method": METHOD_STATIC }),
        }
    }

    fn digits(self) -> usize {
        if self == Method::StaticCode {
            STATIC_DIGITS
        } else {
            DYNAMIC_DIGITS
        }
    }
}

/// What the connection gives each step.
pub struct Link<'a> {
    pub suite: &'static str,
    /// The handshake hash.
    pub hash: &'a [u8],
    /// Pairing activations since the last handshake.
    pub index: u32,
    /// The player's pairing key, if the session has it.
    pub pairing_psk: Option<[u8; 32]>,
}

/// What the player committed to, and the server's answer.
#[derive(Clone, Copy)]
struct Nonces {
    commit: [u8; 32],
    ours: [u8; 32],
}

struct Code {
    /// None for a static code.
    nonces: Option<Nonces>,
    round: u32,
}

enum Step {
    /// For the player to begin.
    Init,
    /// For the token pairing's key.
    TokenKey,
    /// For the operator's code.
    Code(Code),
    /// For the player's share.
    Share(Code, String, Vec<u8>, Box<Exchange>),
    /// For the player's tag.
    Confirm(Code, String, Vec<u8>, Box<Keys>),
    /// For the sealed key.
    SealedKey(Vec<u8>, Box<Keys>),
}

/// One attempt.
pub struct Attempt {
    method: Method,
    step: Step,
    since: Instant,
}

/// What a step comes to.
#[derive(Debug)]
pub enum Outcome {
    /// Send this, if anything, and go on.
    Go(Option<(&'static str, Value)>),
    /// It is over: tell the player why, if it does not know, and the
    /// operator in words.
    Over(Option<&'static str>, String),
    /// The player has made this key.
    Paired([u8; 32]),
    /// What no honest player sends: close the connection.
    Broken(&'static str),
}

const GO: Outcome = Outcome::Go(None);

fn b64_32(p: &Value, field: &str) -> Option<[u8; 32]> {
    p[field].as_str().and_then(proto::key_from_b64url)
}

/// `n` bytes of base64url.
fn b64(p: &Value, field: &str, n: usize) -> Option<Vec<u8>> {
    p[field]
        .as_str()
        .and_then(proto::from_b64url)
        .filter(|b| b.len() == n)
}

/// Why a player called it off, in words.
fn in_words(reason: &str) -> String {
    match reason {
        "attempt_timeout" => "it took too long",
        "concurrent_attempt" => "the player is busy with another server",
        "method_not_supported" => "the player does not offer this now",
        "pairing_code_mismatch" => "the code was not right",
        "user_cancelled" => "it was cancelled on the player",
        _ => "the player called it off",
    }
    .to_string()
}

/// Whether `kind` belongs to pairing.
pub fn is_pairing(kind: &str) -> bool {
    kind.starts_with("client/pair-") || kind == "pair/abort"
}

/// Whether a message is about the attempt that `index` counts, and not an
/// earlier one. Those that carry no index always are. `begun` is whether
/// the player has begun the attempt.
pub fn is_current(index: u32, begun: bool, kind: &str, p: &Value) -> Result<bool, &'static str> {
    if !matches!(
        kind,
        "client/pair-pending" | "client/pair-init" | "pair/abort"
    ) {
        return Ok(true);
    }
    if kind == "pair/abort" && p["pairing_index"].is_null() {
        // Required since December 2026, and players from before leave it
        // out (aiosendspin 14 does). Theirs may be late, unless the reason
        // is one that only the start of an attempt gives.
        let at_start = matches!(
            p["reason"].as_str(),
            Some("method_not_supported" | "concurrent_attempt")
        );
        return Ok(index == 1 || begun || at_start);
    }
    match proto::integer(&p["pairing_index"]) {
        Some(i) if i == i64::from(index) => Ok(true),
        Some(i) if (0..i64::from(index)).contains(&i) => Ok(false),
        _ => Err("a bad pairing_index"),
    }
}

impl Attempt {
    pub fn new(method: Method) -> Self {
        Self {
            method,
            step: Step::Init,
            since: Instant::now(),
        }
    }

    /// Whether the player has begun it.
    pub fn begun(&self) -> bool {
        !matches!(self.step, Step::Init)
    }

    /// Whether it has gone on for longer than any player lets it.
    pub fn expired(&self) -> bool {
        let limit = match self.step {
            Step::Init => WINDOW,
            _ => ATTEMPT_TIMEOUT + ATTEMPT_TIMEOUT / 4,
        };
        self.since.elapsed() > limit
    }

    /// The operator has typed a code. `None` if none is asked for now.
    pub fn enter(&mut self, l: &Link, typed: &str) -> Option<Result<Outcome, String>> {
        let Step::Code(_) = &self.step else {
            return None;
        };
        let digits = self.method.digits();
        let Some(digits) = pairing::clean_code(typed, digits) else {
            return Some(Err(format!("the code has {digits} digits")));
        };
        let Step::Code(code) = std::mem::replace(&mut self.step, Step::Init) else {
            unreachable!("checked above");
        };
        let sid = pairing::session_id(l.hash, l.index, code.round);
        let ours = pairing::exchange(Role::Initiator, &digits, &sid);
        let share = proto::b64url(ours.share());
        self.step = Step::Share(code, digits, sid, Box::new(ours));
        Some(Ok(Outcome::Go(Some((
            "server/pair-auth",
            json!({ "pake_msg_1": share }),
        )))))
    }

    pub fn progress(&self, message: Option<String>) -> Progress {
        match &self.step {
            Step::Init => Progress::Waiting { message },
            Step::Code(c) => Progress::EnterCode {
                digits: self.method.digits(),
                dynamic: self.method == Method::DynamicCode,
                wrong_codes: c.round - 1,
            },
            _ => Progress::Checking,
        }
    }

    /// A pairing message from the player, about this attempt.
    pub fn on_message(&mut self, l: &Link, kind: &str, p: &Value) -> Outcome {
        const FIELD: Outcome = Outcome::Broken("a bad pairing field");
        if kind == "pair/abort" {
            return match p["reason"].as_str() {
                Some(r) => Outcome::Over(None, in_words(r)),
                None => FIELD,
            };
        }
        match (std::mem::replace(&mut self.step, Step::Init), kind) {
            (Step::Init, "client/pair-init") => {
                self.since = Instant::now();
                match self.method {
                    Method::Token => {
                        self.step = Step::TokenKey;
                        GO
                    }
                    Method::StaticCode => {
                        self.step = Step::Code(Code {
                            nonces: None,
                            round: 1,
                        });
                        GO
                    }
                    Method::DynamicCode => {
                        let Some(commit) = b64_32(p, "commit_B") else {
                            return FIELD;
                        };
                        let ours = rand::random();
                        self.step = Step::Code(Code {
                            nonces: Some(Nonces { commit, ours }),
                            round: 1,
                        });
                        Outcome::Go(Some((
                            "server/pair-init",
                            json!({ "nonce_A": proto::b64url(&ours) }),
                        )))
                    }
                }
            }
            // Before it begins, what else comes is from an earlier attempt.
            (Step::Init, _) => GO,
            (Step::TokenKey, "client/pair-finalize") => match b64_32(p, "long_term_psk") {
                Some(psk) => self.paired(l, psk),
                None => FIELD,
            },
            (Step::Share(code, digits, sid, ours), "client/pair-auth") => {
                let Some(theirs) = b64_32(p, "pake_msg_2") else {
                    return FIELD;
                };
                let Some(keys) = ours.finish(&theirs) else {
                    return Outcome::Broken("a share of low order");
                };
                let tag = proto::b64url(&keys.tag());
                self.step = Step::Confirm(code, digits, sid, Box::new(keys));
                Outcome::Go(Some(("server/pair-confirm", json!({ "server_kc": tag }))))
            }
            (Step::Confirm(mut code, ..), "client/pair-retry") if code.nonces.is_some() => {
                if code.round >= ROUND_LIMIT {
                    return Outcome::Over(
                        Some("pairing_code_mismatch"),
                        in_words("pairing_code_mismatch"),
                    );
                }
                code.round += 1;
                self.step = Step::Code(code);
                Outcome::Go(Some(("server/pair-init", json!({}))))
            }
            (Step::Confirm(code, digits, sid, keys), "client/pair-confirm") => {
                let Some(tag) = b64(p, "client_kc", 64) else {
                    return FIELD;
                };
                if !keys.verify(&tag.try_into().expect("64 bytes")) {
                    return Outcome::Over(
                        Some("pairing_code_mismatch"),
                        in_words("pairing_code_mismatch"),
                    );
                }
                if let Some(n) = &code.nonces {
                    let nonce = b64(p, "wrapped_nonce_B", 48)
                        .and_then(|s| pairing::open(l.suite, Sealed::Nonce, &sid, &keys.isk, &s));
                    let fits = nonce.is_some_and(|b| {
                        pairing::commit(&b) == n.commit
                            && pairing::dynamic_code(l.hash, &n.ours, &b) == digits
                    });
                    if !fits {
                        // Someone is between the two.
                        return Outcome::Broken("a code that is not this connection's");
                    }
                }
                self.step = Step::SealedKey(sid, keys);
                GO
            }
            (Step::SealedKey(sid, keys), "client/pair-finalize") => {
                let psk = b64(p, "wrapped_psk", 48)
                    .and_then(|s| pairing::open(l.suite, Sealed::Psk, &sid, &keys.isk, &s));
                match psk {
                    Some(psk) => self.paired(l, psk),
                    None => FIELD,
                }
            }
            _ => Outcome::Broken("a pairing message out of turn"),
        }
    }

    fn paired(&self, l: &Link, psk: [u8; 32]) -> Outcome {
        if pairing::is_fresh_psk(&psk, l.pairing_psk.as_ref()) {
            Outcome::Paired(psk)
        } else {
            Outcome::Broken("a key that others know")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_methods_the_operator_can_use_count() {
        let m = |v: Value| Methods::parse(&v);
        let all = m(json!({
            "pairing_psk": { "locations": ["device"] },
            "static_pairing_code": {},
            "dynamic_pairing_code": { "out_channels": ["smell", "speaker"], "formats": ["qr_code", "digits"] },
            "future": 7,
        }));
        assert_eq!(all.code(), Some(Method::DynamicCode));
        assert!(all.token && all.static_code);
        let qr = m(json!({
            "pairing_psk": {}, "static_pairing_code": {},
            "dynamic_pairing_code": { "out_channels": ["display"], "formats": ["qr_code"] },
        }));
        assert_eq!(qr.code(), Some(Method::StaticCode));
        assert_eq!(m(json!({ "pairing_psk": {} })).code(), None);
        assert_eq!(m(Value::Null), Methods::default());
    }

    #[test]
    fn test_messages_of_an_earlier_attempt_are_told_apart() {
        let at = |i: Value| json!({ "pairing_index": i });
        let is = |begun, kind, p: Value| is_current(2, begun, kind, &p);
        assert_eq!(is(false, "client/pair-init", at(json!(2))), Ok(true));
        assert_eq!(is(true, "pair/abort", at(json!(1.0))), Ok(false));
        assert!(is(true, "pair/abort", at(json!(3))).is_err());
        assert!(is(false, "client/pair-pending", json!({})).is_err());
        assert_eq!(is(true, "client/pair-auth", json!({})), Ok(true));
        // Older players' aborts, which do not say.
        let wrong = json!({ "reason": "pairing_code_mismatch" });
        assert_eq!(is(true, "pair/abort", wrong.clone()), Ok(true));
        assert_eq!(is(false, "pair/abort", wrong.clone()), Ok(false));
        assert_eq!(is_current(1, false, "pair/abort", &wrong), Ok(true));
        let not_offered = json!({ "reason": "method_not_supported" });
        assert_eq!(is(false, "pair/abort", not_offered), Ok(true));
    }
}
