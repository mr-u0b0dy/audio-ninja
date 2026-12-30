# Plan: D5 Spotify through Spotify's own player

- **Card**: [D5](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `docs/D5-spotify-guide`

## Goal

Pick Audio Ninja in the Spotify app, without Spotify code in Audio Ninja. The card has the reason why it is not a receiver.

## Design

- **Soloist → an output of its own → that output's monitor → Audio Ninja.** Soloist takes a PipeWire node name
  (`--audio-device`), and D1 plays monitors.
- **Not D1's "Audio Ninja" output**: it is gone while something else is loaded. See the report.
- Everything about Soloist is linked to Spotify's documentation and named as untested.

## Tests

PipeWire and WirePlumber in a virtual machine, a virtual output in place of the speakers, `pw-play` in place of Soloist
(32-bit float at 44.1 kHz, as Soloist sends). The level of a tone at the speakers' output says whether it arrives, once.
