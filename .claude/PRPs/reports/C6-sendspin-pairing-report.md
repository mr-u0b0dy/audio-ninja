# Report: C6 Sendspin pairing + spec refresh

- **Plan**: [C6-sendspin-pairing.plan.md](../plans/completed/C6-sendspin-pairing.plan.md)
- **Branch**: `feat/C6-sendspin-pairing`
- **Status**: built and tested in simulation / loopback only, also with Music Assistant's Sendspin
  library. The Music Assistant app, real speakers and a real network were not tried.

## What was built

- **As a player** (`receivers/sendspin`): someone opens pairing for five minutes, the server asks,
  and Audio Ninja shows six digits to type into it. A token does the same without a code. "Only
  paired servers can play" (`unpaired_access = false`) refuses every other server.
- **As a server** (`--sendspin-port`): pairs players by the code they show or speak, a printed
  eight-digit code or a token. Players that insist on pairing were listed but silent before.
- Paired sides use a long-term key in every later handshake, over restarts.
- **API, CLI and the app's Settings** for both.

## Decisions and deviations

- **Defaults are unchanged**: any server on the local network may play until someone limits it. What
  worked without pairing works the same.
- **No version check was needed**: the spec's core version is still 1 and unpaired sessions did not
  change between `5240573` and `ab78a8f`.
- **`pair/abort` without `pairing_index` is accepted.** The spec requires the field, but aiosendspin
  14.0.2 leaves it out as a player.
- **One server at a time.** A server can't pair while another one plays; the guide says to stop the music
  first.
- **While the code is up**, what unpaired servers play is silent and their titles are hidden, so that a
  stranger can't pass off a code of its own.
- **Left out**: QR codes (tokens are pasted as text), and changing the long-term keys now and then,
  which the spec recommends but does not require.
- After unpairing a player, it is back as an unpaired one once it connects or is found again.

## Tests

- Core: the CPace draft's vectors and unit tests; `sendspin_player_tests.rs` (20) and
  `sendspin_tests.rs` (10); `fuzz_parsers_tests.rs` covers the new messages.
- Daemon: `receivers_synced_tests.rs` pairs over the API and keeps strangers out; `persist` loads
  the older setup file.
- App: 9 tests of the two parts of Settings.
- By hand, not in CI, on one computer: **aiosendspin 14.0.2** as the server paired by code (a wrong
  one first) and by token, played, was refused while only another server was paired, and was recognised
  after a restart. As players, it paired by shown code, printed code and token with both cipher
  suites, got the audio, and was paired again after it had forgotten. The app's screens were
  looked at in Chromium during this.

## Dependencies and licences

No new package in `Cargo.lock`. Used directly now, and pulled in by others before: `hmac` (MIT OR
Apache-2.0), `curve25519-dalek` (BSD-3-Clause) and `fiat-crypto` (MIT OR Apache-2.0 OR
BSD-1-Clause). aiosendspin (Apache-2.0) was only run for the test.

## Needs a human

- Pair with the Music Assistant app, in both directions, and play.
- A real Sendspin speaker: does it say how to start pairing?
