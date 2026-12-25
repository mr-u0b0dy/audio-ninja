# Plan: D4 AirPlay 1 (RAOP) receiver

## Summary
A second receiver on D3's framework: Audio Ninja as an AirPlay 1 speaker. Senders find it
over mDNS (`_raop._tcp`), set up a session over RTSP and send Apple Lossless or PCM over
RTP/UDP, which is played at the time the sender asks for.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase D4
- **Branch**: `feat/D4-airplay-raop`

## Sources
Public, unofficial protocol descriptions only (the Unofficial AirPlay Protocol
Specification and openairplay.github.io), RFC 2326, 4566 and 3550. No GPL source, no code of
other receivers.

## Decision: no Apple key
Senders may ask an AirPlay 1 speaker to sign a challenge or to decrypt an AES key with an RSA
private key from Apple's licensed speakers. That key is Apple's, not a protocol description,
so it is not used. `et=0` is announced, a challenge goes unanswered, and an encrypted session
is refused with a reason the user can see. Consequence: Apple's own devices may not play.

## Core `receiver/raop/`
`rtsp` (requests, answers, `Transport`, parameters), `sdp`, `dmap`, `packets` (audio, sync,
timing, resend), `buffer` (order, missing packets, when each is due), `timeline` (the sender's
clock and frames to ours, on `clock::ClockEstimator`), `audio` (symphonia's ALAC, PCM), and
the mDNS announcement. `live.rs`: `LiveWriter::flush`, so nothing from before a seek is heard.

## Daemon `receivers/raop.rs`
One RTSP listener (49220) and a task per connection; one player task per session with the UDP
sockets (49220 to 49222). The first due packet loads a `LiveInput` through
`ReceiverHub::load`, so opening a session does not interrupt what plays. FLUSH pauses the
engine. A busy receiver answers 453.

## Security
Off by default, own ports, local-network addresses only, RTSP only (a web page can only send
HTTP), packets only from the session's address, bounded sizes, connections and buffers; a
packet that breaks the decoder costs only itself.

## Tests first
Core units and fixtures; a compressed ALAC fixture decoded bit for bit; fuzzing of every
parser and the decoder. Daemon: a simulated sender over real sockets (start, timing, titles,
volume, lost packets, pause and seek, drop-out, takeover, refusals, off and restart).

## Not in scope
AirPlay 2, encryption, passwords, cover pictures, remote control of the sender (DACP), AAC,
RTP over TCP, IPv6.
