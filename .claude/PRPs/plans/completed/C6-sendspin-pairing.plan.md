# Plan: C6 Sendspin pairing + spec refresh

## Summary
Follow the Sendspin specification as it is now, and pair in both directions: Audio Ninja as a server
with the players it plays on (C-track sink), and as a player with servers such as Music Assistant (D6).

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase C6
- **Branch**: `feat/C6-sendspin-pairing`

## Sources
The Sendspin specification at `ab78a8f` (`README.md`, `pairing.md`) and, for the password-authenticated
key exchange it names, the CFRG draft of CPace with its test vectors. No code of other
implementations.

## The spec against the code
The core version is still 1, and the messages of unpaired sessions did not change since the commit the
code followed (`5240573`). So nothing needs a version check: pairing is added beside what is there, and a
peer that knows nothing of it sees the same session as before.

## Core
- `sink/sendspin/cpace.rs`: CPACE-X25519-SHA512, checked against the draft's vectors.
- `sink/sendspin/pairing.rs`: what both sides share: tokens, codes, commitments, limits, sealing.
- `sink/sendspin/trust.rs`: the pairings of one side in a file, 32 at most.
- `sink/sendspin/pairs.rs`: the server's side of an attempt. `sink/sendspin.rs` runs it, uses the
  long-term key in the handshake, and falls back to an unpaired session with a player that forgot.
- `receiver/sendspin/{pairing,veil}.rs`: the player's side, with a window that someone opens, a
  dynamic code of six digits and a token; what unpaired servers play is hidden while the code is up.

## Daemon, CLI, app
- Additive `unpaired_access` in `ReceiverConfig`; `pairing` in the receiver's view; new routes
  under `/receivers/{id}/pairing` and `/sendspin/players`.
- `audio-ninja receivers pair|only-paired|forget`, `audio-ninja sendspin list|pair|unpair`.
- Settings: pairing under the Sendspin receiver, and a section for the players.

## Security
Unpaired servers may play as before until someone turns that off. Codes are single use, 20 rounds at
most in a window of five minutes that a person opens. Secrets are never logged; the token is only read
when asked for. The files are readable by their owner only.

## Tests first
The draft's vectors; each side of ours against a test peer written from the specification, with wrong
codes, tampering, limits, restarts and forgotten pairings; ours against ours; the parsers' fuzz tests; the
daemon's routes over real sockets; an old setup file. By hand: aiosendspin in both roles.

## Not in scope
QR codes, a static code for our player, rotating long-term keys, more roles.
