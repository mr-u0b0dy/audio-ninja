# Report: C4 Opus for native RTP and Snapcast, FLAC for Snapcast

- **Plan**: [C4-opus-rtp-snapcast.plan.md](../plans/completed/C4-opus-rtp-snapcast.plan.md)
- **Branch**: `feat/C4-opus-rtp-snapcast`
- **Status**: built and tested in simulation / loopback only, and with the stock snapclient
  0.27.0 on one machine. No real speaker or Wi-Fi network.

## What was built

- **Coders** (`crates/core/src/sink/codec.rs`): `SinkCodec`, `CodecStatus`, `OpusStream`,
  `FlacStream`.
- **Native speakers**: Opus as RTP payload type 97, `codecs` in `hello`, decoding and loss
  concealment in `Playout`; `audio-ninja-speaker` says which codec it plays.
- **Snapcast**: `flac` and `opus` streams with their codec headers.
- **Engine**: `SpeakerSink::end_of_stream`, called when a source ends, so the last few
  milliseconds that do not fill a packet are still heard.
- **Daemon and CLI**: `POST /api/v1/sinks/codec`, `codec` in `GET /sinks`, `[[codecs]]` in the
  setup file, `audio-ninja sinks codec`.
- **Docs**: network speakers (with the protocol), Snapcast, API reference, OpenAPI,
  configuration, CLI table, CHANGELOG.

## Bandwidth

One channel, 48 kHz, five seconds of chords and noise, measured on the wire by
`test_bandwidth_per_channel`. FLAC and Opus vary with the music.

| | PCM | FLAC | Opus |
|---|---|---|---|
| Network speaker (RTP, UDP and IP headers included) | 824 kbit/s | - | 123 kbit/s |
| Snapcast (Snapcast headers included, TCP/IP not) | 782 kbit/s | 492 kbit/s | 112 kbit/s |

Twelve speakers: about 9.9 Mbit/s as PCM, 1.5 Mbit/s as Opus.

## Cost

`opus-pure` in a release build on a cloud x86-64 core: coding one channel takes 0.34 % of the
core, decoding 0.12 %. Not measured on a Raspberry Pi or an ESP32 (C10).

## Timing

Decoded Opus matches the input to better than 30 dB when lined up by its presentation times
(one sample off would leave 24 to 25 dB), at 48, 44.1 and 96 kHz. In the routing test a
speaker changed to Opus while playing stays within 2 ms of when it is due, as with PCM.

## Decisions and deviations

- **Default stays PCM** for every speaker: nothing changes until someone chooses.
- **No config version bump.** The card says "with config migration"; `[[codecs]]` is a new
  optional section, so older files load as they are (tested), like the sections of A5, D2 and
  C1. The file stays at version 3.
- **FLAC only for Snapcast**, as in the card. The native protocol has PCM and Opus.
- **Opus bitrate is fixed** at 96 kbit/s per channel. No setting for it yet.
- **Opus always runs at 48 kHz.** Other rates are converted in that speaker's sink only, so
  local outputs keep the file's rate.
- **Old speakers** ignore the new `hello` field and payload type 97 is never sent to them.
  Protocol version stays 1. C11 can add channels the same way.
- **Snapcast clients are not asked** what they decode, because the protocol does not say.
  Stock clients take all three.
- **Shared code touched**: `end_of_stream` in the sink trait and the engine's drain step, and
  a `codec` field in every sink's `SinkInfo` (`None` elsewhere).
- **CI** installs `snapclient` (GPL-3.0, run as a separate program in one test, not linked or
  shipped) on the Linux test job.
- **GUI**: no codec control yet; J6 (Room and layout editor) can use `available` in `/sinks`.

## Dependencies and licences

None added. `opus-pure` 0.2.7 (BSD-3-Clause), used for decoding since D2, now also encodes.

## Needs a human

- Opus on real Wi-Fi speakers: dropouts, sync and sound (G1 measures sync with it).
- An ESP32 Snapcast client on FLAC and Opus.
