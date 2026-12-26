# Report: D6 Snapcast / Sendspin source (client role)

- **Plan**: [D6-snapcast-sendspin-source.plan.md](../plans/completed/D6-snapcast-sendspin-source.plan.md)
- **Branch**: `feat/D6-snapcast-sendspin-source`
- **Status**: built and tested in simulation / loopback only; Music Assistant has not been used

## What was built

- **Core `receiver/synced/`, `receiver/snapcast.rs`, `receiver/sendspin/`**: the Snapcast client and
  the Sendspin player, on a shared decoder and schedule.
- **Daemon `receivers/`**: `snapcast` (connects out, finds a server over mDNS, reconnects) and
  `sendspin` (TCP 8928, announced as `_sendspin._tcp`), on a shared `playout.rs`.
- **API, CLI, setup file**: `server` and `connected_to`; `receivers enable snapcast --server`;
  optional `server` and `last_server` under `[receivers.<id>]`.
- **Shared code moved, not changed in behaviour**: the mDNS announcement out of `receiver/raop`
  into `receiver/announce.rs`; the WebSocket accept and the encrypted channel of `sink/sendspin.rs`
  are now used by the player too. The sinks' and AirPlay's tests pass as they were.
- **Docs**: `guide/music-servers.md`, configuration, API reference, OpenAPI, `SECURITY.md`, CLI
  README, CHANGELOG.

## Against the card

- Snapclient role, PCM/FLAC/Opus: done.
- Sendspin player role: done, unpaired only.
- The remote clock mapped to the engine clock: done.
- "Loopback test (our snapserver sink → our snapclient source) plays bit-exact PCM": done
  (`snapcast_client_tests.rs`, PCM and FLAC).
- **The goal's "Music Assistant can feed Audio Ninja" is not shown.** No Music Assistant was run.

## Decisions and deviations

- **Timing**: audio goes to the engine 350 ms before it is heard, as with AirPlay (300 ms queue,
  about 50 ms of sound card). Outputs with a longer delay are later by that much. Not measured.
- **The first moments of a stream** can lose less than two audio blocks, because a live input
  starts with its newest audio; every frame after that is what was sent.
- **Something else played on Audio Ninja** takes over. The Sendspin server is told; Snapcast has
  no message for it. Either plays again after its next stop and start.
- **Volume** is the engine's, on the 0 to 100 scale of both protocols (amplitude is the
  percentage to the power 1.5). Changes made on Audio Ninja are reported to the server.
- **Snapcast without `server`** takes the first one announced from a local address, and never the
  daemon's own. An own server that is set by address is refused too, with the reason.
- **Ogg** Snapcast streams are refused with the reason: they would need a page-by-page decoder.
- **The app** shows both with its existing rows. The Snapcast server's address can be set only from
  the command line or the API for now.
- **One older test changed**: `test_live_input_plays_through_the_engine` failed on some macOS CI
  runners, on `main` too, because sleeps there run tens of ms late. It now allows for the time its
  threads overslept; on a computer that keeps up it is as strict as before.
- No setup-file version bump: the new fields are optional and fit D3's section.

## Tests

- Core: unit tests; `snapcast_client_tests.rs` (6), `sendspin_player_tests.rs` (11), and
  `fuzz_parsers_tests.rs` for the new parsers.
- Daemon `receivers_synced_tests.rs` (6), over real sockets on loopback.
- By hand, not in CI: the **stock snapserver 0.27.0** sent random audio to the client. PCM (16 and
  24-bit) and FLAC (16-bit at 48 kHz, 24-bit at 44.1 kHz) arrived bit for bit, Opus played, 32-bit
  PCM lost what is below 24 bits, and volume went both ways. **Two daemons on a virtual network**
  found each other over mDNS and played by both ways in; neither found itself.

## Dependencies and licences

None added. snapserver (GPL-3.0) was run as a test server; nothing of it is in the repository.

## Needs a human

- Music Assistant with its Sendspin and Snapcast providers: is Audio Ninja listed, does it play,
  and does it insist on pairing?
- Audio Ninja in a group with other real players: are they in step?
- A real Wi-Fi network.
