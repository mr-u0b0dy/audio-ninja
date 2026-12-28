// SPDX-License-Identifier: Apache-2.0

//! Sendspin pairing, as far as a server and a player share it: the keys a
//! session can have, pairing tokens, the code a player shows, and what
//! crosses the wire sealed. From the specification's "Pairing" section.
//!
//! - **Token**: the player's long-lived pairing key and its id in one
//!   string, copied from the player into the server.
//! - **Dynamic code**: six digits that player and server derive from their
//!   connection, shown by the player and typed into the server. An
//!   attacker between them would make the two see different codes.
//! - **Static code**: eight digits fixed for the player.
//!
//! With a code, [`super::cpace`] proves that both sides have the same one.
//! Each pairing leaves both with a key of their own, kept in a
//! [`super::trust::TrustStore`].

use std::time::Duration;

use sha2::{Digest, Sha256};
use snow::params::CipherChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};

use super::cpace::{Exchange, Role};
use super::proto::{self, SENTINEL_PSK};

/// Rounds a pairing window or an attempt may have.
pub const ROUND_LIMIT: u32 = 20;
/// How long a player accepts pairing for once its user asked for it.
pub const WINDOW: Duration = Duration::from_secs(5 * 60);
/// How long one attempt may take.
pub const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(2 * 60);
/// Digits of a dynamic and of a static code.
pub const DYNAMIC_DIGITS: usize = 6;
pub const STATIC_DIGITS: usize = 8;

/// The pairing methods, as they are called on the wire.
pub const METHOD_TOKEN: &str = "pairing_psk";
pub const METHOD_DYNAMIC: &str = "dynamic_pairing_code";
pub const METHOD_STATIC: &str = "static_pairing_code";

/// What a session's pre-shared key is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Made by a pairing of these two: both are who they say they are.
    LongTerm,
    /// The player's pairing key, from its token.
    Pairing,
    /// The published key, which proves nothing.
    Sentinel,
}

impl Category {
    /// Its `psk_category`.
    pub fn code(self) -> &'static str {
        match self {
            Self::LongTerm => "lt",
            Self::Pairing => "pr",
            Self::Sentinel => "sn",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        [Self::LongTerm, Self::Pairing, Self::Sentinel]
            .into_iter()
            .find(|c| c.code() == code)
    }
}

/// Whether a key that a pairing delivered may be used: not one that others
/// know.
pub fn is_fresh_psk(psk: &[u8; 32], pairing_psk: Option<&[u8; 32]>) -> bool {
    *psk != SENTINEL_PSK && Some(psk) != pairing_psk
}

// ===== Tokens =====

const TOKEN_PREFIX: &str = "SP:";
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32(data: &[u8]) -> String {
    let (mut out, mut bits, mut n) = (String::new(), 0u32, 0);
    for b in data {
        bits = bits << 8 | u32::from(*b);
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(BASE32[(bits >> n & 31) as usize] as char);
        }
    }
    if n > 0 {
        out.push(BASE32[(bits << (5 - n) & 31) as usize] as char);
    }
    out
}

fn from_base32(s: &str) -> Option<Vec<u8>> {
    // Lengths that no number of whole bytes gives.
    if matches!(s.len() % 8, 1 | 3 | 6) {
        return None;
    }
    let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
    for c in s.bytes() {
        let v = BASE32.iter().position(|b| *b == c)?;
        bits = bits << 5 | v as u32;
        n += 5;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// The token (version 0) that pairs any server with the player whose
/// public key and pairing key these are.
pub fn token(client_key: &[u8; 32], pairing_psk: &[u8; 32]) -> String {
    let body = base32(&[&client_key[..], pairing_psk].concat()).replace('2', "9");
    format!("{TOKEN_PREFIX}0{body}")
}

/// The player's public key and pairing key in a token as someone typed or
/// pasted it.
pub fn parse_token(input: &str) -> Option<([u8; 32], [u8; 32])> {
    let s = input.trim().to_ascii_uppercase();
    let s = s.strip_prefix(TOKEN_PREFIX).unwrap_or(&s);
    let payload = from_base32(&s.strip_prefix('0')?.replace('9', "2"))?;
    let key = payload.first_chunk::<32>()?;
    // What follows is for later versions of the specification.
    let psk = payload[32..].first_chunk::<32>()?;
    Some((*key, *psk))
}

// ===== Codes =====

/// A typed code without the spaces and hyphens people put in, if it is
/// `digits` digits.
pub fn clean_code(input: &str, digits: usize) -> Option<String> {
    let code: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    (code.len() == digits && code.bytes().all(|b| b.is_ascii_digit())).then_some(code)
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// `commit_B`: what the player commits to before it knows anything of the
/// server's.
pub fn commit(nonce_b: &[u8; 32]) -> [u8; 32] {
    sha256(&[b"sendspin-pair-commit-v1", nonce_b])
}

/// The dynamic code of a connection with the handshake hash `h`.
pub fn dynamic_code(h: &[u8], nonce_a: &[u8; 32], nonce_b: &[u8; 32]) -> String {
    let digest = sha256(&[b"sendspin-pairing-code-derive-v1", h, nonce_a, nonce_b]);
    let n = digest
        .iter()
        .fold(0u32, |n, b| (n * 256 + u32::from(*b)) % 1_000_000);
    format!("{n:06}")
}

/// The CPace session id of a round.
pub fn session_id(h: &[u8], pairing_index: u32, round: u32) -> Vec<u8> {
    [
        b"sendspin-pair-pake-v1",
        h,
        &pairing_index.to_be_bytes(),
        &round.to_be_bytes(),
    ]
    .concat()
}

/// One side of a round's exchange over `code`.
pub fn exchange(role: Role, code: &str, sid: &[u8]) -> Exchange {
    Exchange::new(role, code.as_bytes(), sid, [b"server", b"client"])
}

/// What is sent sealed under the key of a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sealed {
    /// The new long-term key.
    Psk,
    /// The opening of the commitment.
    Nonce,
}

fn cipher(suite: &str, what: Sealed, sid: &[u8], isk: &[u8; 64]) -> Box<dyn snow::types::Cipher> {
    let label: &[u8] = match what {
        Sealed::Psk => b"sendspin-pair-psk-wrap-v1",
        Sealed::Nonce => b"sendspin-pair-nonce-wrap-v1",
    };
    let choice = if suite.contains("AESGCM") {
        CipherChoice::AESGCM
    } else {
        CipherChoice::ChaChaPoly
    };
    let mut c = DefaultResolver
        .resolve_cipher(&choice)
        .expect("both suites are built in");
    c.set(&sha256(&[label, sid, isk]));
    c
}

/// Seal `value` with the suite of the connection.
pub fn seal(
    suite: &str,
    what: Sealed,
    sid: &[u8],
    isk: &[u8; 64],
    value: &[u8; 32],
) -> [u8; 32 + proto::TAG_LEN] {
    let mut out = [0; 32 + proto::TAG_LEN];
    cipher(suite, what, sid, isk).encrypt(0, &[], value, &mut out);
    out
}

/// Open what [`seal`] made.
pub fn open(
    suite: &str,
    what: Sealed,
    sid: &[u8],
    isk: &[u8; 64],
    sealed: &[u8],
) -> Option<[u8; 32]> {
    if sealed.len() != 32 + proto::TAG_LEN {
        return None;
    }
    let mut out = [0; 32 + proto::TAG_LEN];
    let n = cipher(suite, what, sid, isk)
        .decrypt(0, &[], sealed, &mut out)
        .ok()?;
    out[..n].try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_specifications_token() {
        let key: [u8; 32] = std::array::from_fn(|i| i as u8);
        let psk: [u8; 32] = std::array::from_fn(|i| 0xe0 + i as u8);
        let t = "SP:0AAAQEAYEAUDAOCAJBIFQYDIOB4IBCEQTCQKRMFYYDENBWHA5DYP6BYPC4PSOLZXH5DU6V97M5XXO74HR6LZ7J5PW674PT6X37T6757Y";
        assert_eq!(token(&key, &psk), t);
        assert_eq!(parse_token(t), Some((key, psk)));
        // As people paste it.
        let loose = format!("  {} \n", t.to_lowercase());
        assert_eq!(parse_token(&loose), Some((key, psk)));
        assert_eq!(parse_token(&t[3..]), Some((key, psk)));
        // More bytes than it needs are for later.
        let longer = base32(&[&key[..], &psk, &[1, 2, 3]].concat()).replace('2', "9");
        assert_eq!(parse_token(&format!("SP:0{longer}")), Some((key, psk)));
        for bad in [
            "",
            "SP:",
            "SP:0",
            &t[..50],
            &t.replacen("SP:0", "SP:1", 1),
            &t.replace('Q', "!"),
            &format!("{t}AA"),
        ] {
            assert_eq!(parse_token(bad), None, "{bad}");
        }
    }

    #[test]
    fn test_dynamic_code_is_the_digest_modulo_a_million() {
        let (h, a, b) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        // From another implementation: int.from_bytes(sha256(...)) % 10**6.
        assert_eq!(dynamic_code(&h, &a, &b), "925243");
        assert_ne!(dynamic_code(&[9; 32], &a, &b), dynamic_code(&h, &a, &b));
    }

    #[test]
    fn test_typed_codes() {
        assert_eq!(clean_code(" 123-456 ", 6).as_deref(), Some("123456"));
        assert_eq!(clean_code("1234 5678", 8).as_deref(), Some("12345678"));
        for bad in ["", "12345", "1234567", "12345a", "１２３４５６"] {
            assert_eq!(clean_code(bad, 6), None, "{bad}");
        }
    }

    #[test]
    fn test_sealed_values() {
        let (sid, isk, value) = (session_id(&[7; 32], 1, 2), [8u8; 64], [9u8; 32]);
        assert_eq!(sid.len(), 21 + 32 + 8);
        assert_eq!(sid[53..], [0, 0, 0, 1, 0, 0, 0, 2]);
        for suite in proto::SUITES {
            let sealed = seal(suite, Sealed::Psk, &sid, &isk, &value);
            assert_eq!(open(suite, Sealed::Psk, &sid, &isk, &sealed), Some(value));
            assert_eq!(open(suite, Sealed::Nonce, &sid, &isk, &sealed), None);
            assert_eq!(open(suite, Sealed::Psk, &sid, &[1; 64], &sealed), None);
            assert_eq!(open(suite, Sealed::Psk, &sid, &isk, &sealed[1..]), None);
        }
    }

    #[test]
    fn test_a_key_others_know_is_refused() {
        assert!(!is_fresh_psk(&SENTINEL_PSK, None));
        assert!(!is_fresh_psk(&[5; 32], Some(&[5; 32])));
        assert!(is_fresh_psk(&[5; 32], Some(&[6; 32])));
    }
}
