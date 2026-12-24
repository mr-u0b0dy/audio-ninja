# Plan: Sendspin sink (PRD phase 8, part 1)

## Summary
Audio Ninja acts as a Sendspin server for players: every connected Sendspin player becomes a
one-channel sink `sendspin:<client_id>`. It is implemented from the specification text only,
pinned to Sendspin/spec commit `5240573c2c18` (2026-12-23, core version 1).

## Scope (part 1)
- **Connections.**
  - Client-initiated: a WebSocket server at `/sendspin` (default port 8927), announced as
    `_sendspin-server._tcp`.
  - Server-initiated: browse `_sendspin._tcp` and connect to players. Never to loopback or
    unspecified addresses; the path is checked; no `Origin` header; no redirects.
- **Handshake.** `client/init` → `server/init` → Noise `KKpsk2`.
  - The server is the initiator.
  - Both suites, `25519_ChaChaPoly_SHA256` and `25519_AESGCM_SHA256`.
  - The prologue is the raw `client/init` bytes followed by the `server/init` bytes.
  - Sentinel PSK only (`psk_category: "sn"`), so every session is unpaired.
  - `server/error` on init failures; any other failure is silent.
- **Identity.** A Curve25519 key that persists in a file next to the daemon config (temporary
  with `--no-config`).
- **Session flow.**
  - `server/hello`, then `client/hello`, then `server/activate`.
  - Activities stay empty until the operator approves the player by routing a speaker to it
    (the spec's "implied approval").
  - Then `['playback']` with `player@v1`, but only if the player has unpaired access enabled
    and supports `player@v1`. Otherwise the sink reports why it cannot play.
  - `group/update` after the first activation and on every playback state change.
- **Messages.**
  - `client/time` is answered with `server/time` (µs on the engine clock, stamped right
    before encryption).
  - `client/state` is tracked: availability, the player object, output delay, min buffer.
  - `client/goodbye` closes the connection.
  - Unknown messages are ignored.
  - Incoming fragmented messages are reassembled under a size limit.
- **Player stream.**
  - Format: PCM 16- or 24-bit at the engine rate. Mono if the player lists it, otherwise
    stereo with the channel duplicated.
  - `stream/start` after the player's state arrives.
  - Audio chunks: type 4, i64 timestamp in µs, u32 send_ahead, 20 ms each.
  - Buffer accounting against `buffer_capacity`.
  - A flush (pause, seek, stop) sends `stream/end`; the next audio sends a new `stream/start`.
- **Lead.** 500 ms, raised to cover the player's `min_buffer_ms + output_delay_ms`; chunks
  that would be later than that are still sent.

## Not in part 1 (documented)
- **Pairing** (pairing PSK, PAKE codes): players must allow unpaired access.
- **FLAC and Opus.** The spec requires FLAC of servers; part 1 only serves players that accept
  PCM at the engine rate.
- **Other roles.** Controller, metadata, artwork, visualizer, color and source are never
  activated, which section 4.1 allows by server policy.
- **Not handled:** multichannel groups, re-handshakes, volume and mute commands.

## Tests
A protocol-level test client built from the spec (snow responder + tungstenite):
- Sentinel constants match the spec.
- Bad `client/init` gets `server/error`.
- Full handshake; empty activation before approval.
- Opening the sink activates playback.
- `client/state` leads to `stream/start` (pcm, 1 channel).
- Audio chunks: header layout, 20 ms, timestamp equals pts/1000, send_ahead ≈ lead.
- `client/time` is answered.
- A flush leads to `stream/end`.
- Server-initiated connection via `connect_to`.
- A player without unpaired access is not activated; its sink says pairing is needed.
- Daemon routing test through the API.
