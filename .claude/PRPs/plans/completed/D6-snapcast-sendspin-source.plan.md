# Plan: D6 Snapcast / Sendspin source (client role)

## Summary
Two more receivers on D3's framework, so that a music server feeds Audio Ninja, which renders to
its own layout: a Snapcast client that connects to a snapserver, and a Sendspin player that servers
such as Music Assistant find and connect to.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase D6
- **Branch**: `feat/D6-snapcast-sendspin-source`

## Sources
Snapcast's binary protocol description and the Sendspin specification, as for our sinks
(`sink/snapcast.rs`, `sink/sendspin.rs`). No GPL source, no code of other clients.

## Core
- `receiver/synced/`: what both share. `Event`s for whoever plays the audio, `Command`s back;
  chunk decoding (PCM, FLAC, Opus); a schedule that maps the server's clock to ours
  (`clock::ClockEstimator`) and hands audio over 350 ms before it is heard, as for AirPlay.
- `receiver/snapcast.rs`: one connection to a server, and finding one over mDNS.
- `receiver/sendspin/`: the player: encryption (shared with the sink), `player@v1` and `metadata@v1`,
  the server's clock filter, and which of several servers is let in.
- `receiver/announce.rs`: the mDNS announcement, taken out of AirPlay's.

## Daemon
- `receivers/playout.rs`: a connection's events to a `LiveInput` through `ReceiverHub::load`;
  pause, takeover, volume both ways. `receivers/snapcast.rs` connects and reconnects;
  `receivers/sendspin.rs` listens on 8928.
- Additive `server` and `last_server` in `ReceiverConfig`; `server` and `connected_to` in the API.
- CLI: `receivers enable snapcast --server`.

## Security
Off by default. Sendspin: local-network addresses only, no web pages, bounded sizes and
connections, key file readable by its owner only; unpaired, so anyone on the network can play, and
the docs say so. Snapcast: connects only to local addresses that it found itself, bounded messages.
Neither plays from the daemon's own server.

## Tests first
Our snapserver to our client, bit for bit (the card's test); our Sendspin server and a test
server written from the specification to our player; fuzzing of the parsers; the daemon with both
over real sockets. By hand: the stock snapserver, and two daemons on a virtual network.

## Not in scope
Sendspin pairing (C6), artwork, controller and visualizer roles, Ogg in Snapcast, Snapcast's
control API, choosing the Snapcast server in the app.
