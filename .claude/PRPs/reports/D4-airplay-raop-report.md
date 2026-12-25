# Report: D4 AirPlay 1 (RAOP) receiver

- **Plan**: [D4-airplay-raop.plan.md](../plans/completed/D4-airplay-raop.plan.md)
- **Branch**: `feat/D4-airplay-raop`
- **Status**: built and tested in simulation / loopback only; no Apple device has been used

## What was built

- **Core `receiver/raop/`**: RTSP, SDP, DMAP titles, the UDP packets, a packet buffer that
  restores order and asks for missing packets, the sender's clock and timeline, ALAC and PCM
  decoding, and the mDNS announcement (`_raop._tcp`, IPv4, renewed when addresses change).
- **Daemon `receivers/raop.rs`**: the `airplay` receiver on D3's framework: RTSP on TCP 49220,
  audio, control and timing on UDP 49220 to 49222 (or free ports if those are taken).
- **`LiveWriter::flush`** (core `live.rs`): drops what is queued, so a seek plays no old audio.
- **`ReceiverHub::update_track`**: titles that arrive while playing.
- `--no-mdns` covers it. API, CLI and `[receivers.airplay]` come from D3's framework.
- **Docs**: `guide/receivers.md`, configuration, API reference, OpenAPI, `SECURITY.md`, CLI
  README, CHANGELOG.

## Against the card

- mDNS `_raop._tcp`, RTSP, RTP ALAC audio with timing: done.
- From public descriptions, no shairport-sync code: yes, see the legal note.
- Unencrypted only, and AirPlay 2-only senders documented: done.
- "Fixture-driven RTSP/RTP tests pass": done.
- **The goal, "iPhones/Macs can AirPlay to it", is not shown.** Apple's devices ask an
  AirPlay 1 speaker for a signature, or encrypt for it, with a private key that Apple ships in
  licensed speakers. Whether any of them goes on without is untested. The docs say not to
  count on it. What works for certain is Linux: PipeWire and PulseAudio.

## Legal note

(Not legal advice.)

- Written from the "Unofficial AirPlay Protocol Specification", its successor at
  openairplay.github.io, and RFC 2326, 4566 and 3550. Shairport, shairport-sync and other
  receivers' sources were not consulted or copied.
- **Apple's RSA private key is not used or included.** It was taken out of an AirPort Express
  and is found in other projects, but it is not a public protocol description, and this
  roadmap allows neither copied nor proprietary material (A6). So `Apple-Challenge` gets no
  `Apple-Response`, and `rsaaeskey`/`fpaeskey` sessions are refused (406).
- `AirTunes/105.1` in the `Server` header and `vs` in the announcement name the protocol
  version that senders look for, as those descriptions show it. The model is `AudioNinja`.
- AirPlay is Apple's trademark; it is used only to say what this works with. Audio Ninja is
  not certified by Apple, and "Works with AirPlay" may not be claimed.
- PulseAudio and PipeWire were run as test senders; nothing of theirs is in the repository.

## Decisions and deviations

- **Timing**: a packet goes to the engine 150 ms before the sender wants it heard (100 ms
  queue, about 50 ms of sound card). Outputs with a longer delay (network speakers, stereo
  zones) are later by that much. Not measured on hardware.
- **Sync may come late**: PipeWire sends its first sync packet a second after the audio.
  Without one, the first packet is heard after 2 s.
- **A sender that goes quiet** for 300 ms counts as paused, so all outputs start again
  together. Shorter gaps are kept as silence.
- **Something else played on Audio Ninja** takes over, but the sender is not told; it plays
  again after its next pause and play. Closing the connection would make some senders
  reconnect and take over at once.
- **Volume**: the sender's dB value (−30 to 0) is the engine's volume, saved like DLNA's.
- **The decoder** (symphonia 0.5's ALAC) panics on a packet that claims more frames than it
  may hold. Such packets are refused first, and any other panic is caught; both are tested.
- **HTTP zones**: an HTTP stream that a player opened before the music starts can have a short
  gap in the first half second. That is the stream's own start (A5), not this receiver.
- `POST /feedback` is answered: PipeWire uses it to check that the speaker is there.
- No setup-file version bump: `[receivers.airplay]` fits D3's section.

## Tests

- Core: 30 unit tests; `raop_tests.rs` (compressed ALAC bit for bit, broken packets);
  `fuzz_parsers_tests.rs` (RTSP, SDP, DMAP, packets through the buffer and timeline).
- Daemon `receivers_airplay_tests.rs` (8), over real TCP and UDP on loopback.
- By hand, not in CI, between two Linux network namespaces: **PulseAudio 16.1** and
  **PipeWire 1.0.5** found it with their own discovery and played a tone that came out as
  clean as the file; volume and pause followed; with 5% of the audio packets dropped,
  PulseAudio sent them again and nothing was lost.

## Dependencies and licences

None added. `if-addrs`, `mdns-sd` and `symphonia` were already used.

## For D5 and D6

`LiveWriter::flush` and `ReceiverHub::update_track` are there to use. `raop.rs` shows how to
pace a remote clock into a `LiveInput`.

## Needs a human

- An iPhone, iPad and Mac: does the speaker show in the AirPlay list, and what happens when it
  is chosen? `audio-ninja receivers list` shows why a sender gave up.
- iTunes for Windows, Music Assistant, OwnTone and other AirPlay 1 senders.
- Lip sync with a sound card, and a real Wi-Fi network.
