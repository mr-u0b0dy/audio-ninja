// SPDX-License-Identifier: Apache-2.0

//! CPace, the exchange that turns a short pairing code into a strong shared
//! key: the suite CPACE-X25519-SHA512 of draft-irtf-cfrg-cpace-21, as an
//! initiator and a responder that confirm the key to each other.
//!
//! Someone on the network who does not know the code learns nothing from
//! the messages to guess it with, and can try one code per exchange.
//!
//! Written from the draft and checked against its test vectors. The curve
//! is `curve25519-dalek`, the field `fiat-crypto`: both take the same time
//! whatever the code is.

use curve25519_dalek::montgomery::MontgomeryPoint;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha512};

const DSI: &[u8] = b"CPace255";
const DSI_ISK: &[u8] = b"CPace255_ISK";
/// SHA-512's input block, bytes.
const HASH_BLOCK: usize = 128;

/// A key confirmation tag.
pub type Tag = [u8; 64];

/// Which side of the exchange one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Initiator,
    Responder,
}

/// One side, once its share is made.
pub struct Exchange {
    role: Role,
    sid: Vec<u8>,
    /// What each side adds to its share: the initiator's, the responder's.
    ad: [&'static [u8]; 2],
    scalar: [u8; 32],
    share: [u8; 32],
}

/// The key both sides have if they used the same code.
pub struct Keys {
    /// CPace's intermediate session key.
    pub isk: [u8; 64],
    role: Role,
    mac_key: [u8; 64],
    /// Share and addition of each side, as the tags cover them.
    sent: [Vec<u8>; 2],
}

/// Append `part` with its length before it (LEB128).
fn lv(out: &mut Vec<u8>, part: &[u8]) {
    let mut n = part.len();
    while n > 127 {
        out.push((n & 127) as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
    out.extend_from_slice(part);
}

fn lv_cat(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in parts {
        lv(&mut out, p);
    }
    out
}

/// The generator that `code` and `sid` give.
fn generator(code: &[u8], ci: &[u8], sid: &[u8]) -> [u8; 32] {
    let head = lv_cat(&[DSI, code]).len();
    let pad = vec![0u8; (HASH_BLOCK - 1).saturating_sub(head)];
    let hash = Sha512::digest(lv_cat(&[DSI, code, &pad, ci, sid]));
    let mut r: [u8; 32] = hash[..32].try_into().expect("32 bytes");
    r[31] &= 0x7f;
    field::elligator2(&r)
}

impl Exchange {
    /// Start with the shared `code` in the session `sid`. `ad` is what the
    /// initiator and the responder add to their shares.
    pub fn new(role: Role, code: &[u8], sid: &[u8], ad: [&'static [u8]; 2]) -> Self {
        Self::with(role, code, b"", sid, ad, rand::random())
    }

    fn with(
        role: Role,
        code: &[u8],
        ci: &[u8],
        sid: &[u8],
        ad: [&'static [u8]; 2],
        scalar: [u8; 32],
    ) -> Self {
        let g = MontgomeryPoint(generator(code, ci, sid));
        Self {
            role,
            sid: sid.to_vec(),
            ad,
            scalar,
            share: g.mul_clamped(scalar).to_bytes(),
        }
    }

    /// The public share to send.
    pub fn share(&self) -> &[u8; 32] {
        &self.share
    }

    /// Take in the other side's share. `None` if it is one that no honest
    /// side sends (a point of low order).
    pub fn finish(self, theirs: &[u8; 32]) -> Option<Keys> {
        let k = MontgomeryPoint(*theirs).mul_clamped(self.scalar).to_bytes();
        if k == [0; 32] {
            return None;
        }
        let shares = match self.role {
            Role::Initiator => [&self.share, theirs],
            Role::Responder => [theirs, &self.share],
        };
        let sent = [
            lv_cat(&[shares[0], self.ad[0]]),
            lv_cat(&[shares[1], self.ad[1]]),
        ];
        let mut h = Sha512::new();
        h.update(lv_cat(&[DSI_ISK, &self.sid, &k]));
        h.update(&sent[0]);
        h.update(&sent[1]);
        let isk: [u8; 64] = h.finalize().into();
        let mut h = Sha512::new();
        h.update(b"CPaceMac");
        h.update(&self.sid);
        h.update(isk);
        Some(Keys {
            isk,
            role: self.role,
            mac_key: h.finalize().into(),
            sent,
        })
    }
}

impl Keys {
    fn mac(&self, of: Role) -> Hmac<Sha512> {
        let mut m = Hmac::<Sha512>::new_from_slice(&self.mac_key).expect("any key length");
        m.update(&self.sent[usize::from(of == Role::Responder)]);
        m
    }

    /// The tag that shows the other side that this one has the key.
    pub fn tag(&self) -> Tag {
        self.mac(self.role).finalize().into_bytes().into()
    }

    /// Whether the other side's tag shows that it has the key.
    pub fn verify(&self, tag: &Tag) -> bool {
        let other = match self.role {
            Role::Initiator => Role::Responder,
            Role::Responder => Role::Initiator,
        };
        self.mac(other).verify_slice(tag).is_ok()
    }
}

/// Arithmetic modulo 2²⁵⁵ − 19, as far as the map to the curve needs it.
mod field {
    use fiat_crypto::curve25519_64::*;

    #[derive(Clone, Copy)]
    struct Fe(fiat_25519_tight_field_element);

    const ZERO: Fe = Fe(fiat_25519_tight_field_element([0; 5]));

    impl Fe {
        fn small(v: u64) -> Self {
            Fe(fiat_25519_tight_field_element([v, 0, 0, 0, 0]))
        }

        fn from_bytes(b: &[u8; 32]) -> Self {
            let mut out = ZERO;
            fiat_25519_from_bytes(&mut out.0, b);
            out
        }

        fn to_bytes(self) -> [u8; 32] {
            let mut out = [0; 32];
            fiat_25519_to_bytes(&mut out, &self.0);
            out
        }

        fn loose(&self) -> fiat_25519_loose_field_element {
            let mut out = fiat_25519_loose_field_element([0; 5]);
            fiat_25519_relax(&mut out, &self.0);
            out
        }

        fn carried(l: &fiat_25519_loose_field_element) -> Self {
            let mut out = ZERO;
            fiat_25519_carry(&mut out.0, l);
            out
        }

        fn add(&self, o: &Fe) -> Self {
            let mut out = fiat_25519_loose_field_element([0; 5]);
            fiat_25519_add(&mut out, &self.0, &o.0);
            Self::carried(&out)
        }

        fn neg(&self) -> Self {
            let mut out = fiat_25519_loose_field_element([0; 5]);
            fiat_25519_opp(&mut out, &self.0);
            Self::carried(&out)
        }

        fn mul(&self, o: &Fe) -> Self {
            let mut out = ZERO;
            fiat_25519_carry_mul(&mut out.0, &self.loose(), &o.loose());
            out
        }

        /// To the power `e`, little-endian. `e` is public.
        fn pow(&self, e: &[u8; 32]) -> Self {
            let mut out = Self::small(1);
            for i in (0..256).rev() {
                out = out.mul(&out);
                if e[i / 8] >> (i % 8) & 1 == 1 {
                    out = out.mul(self);
                }
            }
            out
        }

        /// `self` if `yes` is 1, else `other`, without a branch.
        fn select(yes: u8, this: &Fe, other: &Fe) -> Self {
            let mut out = [0u64; 5];
            fiat_25519_selectznz(&mut out, yes, &other.0 .0, &this.0 .0);
            Fe(fiat_25519_tight_field_element(out))
        }
    }

    /// `p − 2`, for the inverse.
    fn p_minus_2() -> [u8; 32] {
        let mut e = [0xff; 32];
        (e[0], e[31]) = (0xeb, 0x7f);
        e
    }

    /// `(p − 1) / 2`: to this power, a square is 1 and any other −1.
    fn half_p() -> [u8; 32] {
        let mut e = [0xff; 32];
        (e[0], e[31]) = (0xf6, 0x3f);
        e
    }

    /// Elligator 2 for Curve25519: the u coordinate for `r`.
    pub fn elligator2(r: &[u8; 32]) -> [u8; 32] {
        let a = Fe::small(486_662);
        let one = Fe::small(1);
        let r = Fe::from_bytes(r);
        let rr = r.mul(&r);
        // −A / (1 + 2r²). The divisor is never 0, as −1/2 is no square.
        let v = a.neg().mul(&one.add(&rr).add(&rr).pow(&p_minus_2()));
        // v³ + Av² + v = v(v(v + A) + 1)
        let curve = v.mul(&v.mul(&v.add(&a)).add(&one));
        let e = curve.pow(&half_p()).to_bytes();
        // As numbers below p, 1 is odd and −1 is even. (It is never 0: the
        // curve has no such v but 0, and A is not 0.)
        let square = e[0] & 1;
        Fe::select(square, &v, &v.add(&a).neg()).to_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        s.chunks(2)
            .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
            .collect()
    }

    fn hex32(s: &str) -> [u8; 32] {
        hex(s).try_into().unwrap()
    }

    const SID: &str = "7e4b4791d6a8ef019b936c79fb7f2c57";
    const CI: &[u8] = b"\x0bA_initiator\x0bB_responder";
    const AD: [&[u8]; 2] = [b"ADa", b"ADb"];

    /// The draft's vectors for CPace with X25519 and SHA-512.
    #[test]
    fn test_the_drafts_vectors() {
        let sid = hex(SID);
        assert_eq!(
            generator(b"Password", CI, &sid),
            hex32("d04bf6d41f6a289632a2e929fa29bebd51092512a7829fdde7d314b62f05a73f")
        );
        let ya = hex32("21b4f4bd9e64ed355c3eb676a28ebedaf6d8f17bdc365995b319097153044080");
        let yb = hex32("848b0779ff415f0af4ea14df9dd1d3c29ac41d836c7808896c4eba19c51ac40a");
        let a = Exchange::with(Role::Initiator, b"Password", CI, &sid, AD, ya);
        let b = Exchange::with(Role::Responder, b"Password", CI, &sid, AD, yb);
        let (sa, sb) = (*a.share(), *b.share());
        assert_eq!(
            sa,
            hex32("1d13c89278cdadd826f6d8d7f887701430f8380ddc17611cdd6dc989ce0c9f32")
        );
        assert_eq!(
            sb,
            hex32("248cccf6d5cdc3646f0ad593f9e6cef4e69d4945f8372e623512ecea32185623")
        );
        let isk = hex(
            "6e19b875f7a561d6b3ca3dbb9ef42ac55de3e717881018204b8922b4d5e53bb2
             aa82c300bea7b65d2b671da71922ddf6472301b79bc270adfa8bf413285f2263",
        );
        let (a, b) = (a.finish(&sb).unwrap(), b.finish(&sa).unwrap());
        assert_eq!(a.isk[..], isk[..]);
        assert_eq!(b.isk[..], isk[..]);
        assert!(a.verify(&b.tag()) && b.verify(&a.tag()));
        assert!(!a.verify(&a.tag()), "its own tag shows nothing");
    }

    #[test]
    fn test_another_code_or_session_does_not_match() {
        let run = |code: &[u8], sid: &[u8]| {
            let a = Exchange::new(Role::Initiator, b"123456", b"one", AD);
            let b = Exchange::new(Role::Responder, code, sid, AD);
            let (sa, sb) = (*a.share(), *b.share());
            let (a, b) = (a.finish(&sb).unwrap(), b.finish(&sa).unwrap());
            (b.verify(&a.tag()), a.verify(&b.tag()))
        };
        assert_eq!(run(b"123456", b"one"), (true, true));
        assert_eq!(run(b"123457", b"one"), (false, false));
        assert_eq!(run(b"123456", b"two"), (false, false));
    }

    /// The draft's points of low order must end the exchange, and those that
    /// only look like it with the top bit set must not.
    #[test]
    fn test_points_of_low_order_are_refused() {
        let scalar = hex32("af46e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449aff");
        let keys = |theirs: &str| {
            Exchange::with(Role::Responder, b"Password", CI, b"", AD, scalar).finish(&hex32(theirs))
        };
        for bad in [
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0100000000000000000000000000000000000000000000000000000000000000",
            "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
            "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800",
            "5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157",
            "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
            "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        ] {
            assert!(keys(bad).is_none(), "{bad}");
        }
        assert!(keys("daffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff").is_some());
    }

    #[test]
    fn test_long_parts_have_their_length_before_them() {
        // The draft's vector for 128 bytes: 80 01, then the bytes.
        let part: Vec<u8> = (0..128).collect();
        assert_eq!(lv_cat(&[&part])[..3], [0x80, 0x01, 0]);
        assert_eq!(
            lv_cat(&[b"1234", b"5", b"", b"678"]),
            hex("043132333401350003363738")
        );
    }
}
