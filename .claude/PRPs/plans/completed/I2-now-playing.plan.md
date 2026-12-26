# Plan: I2 Now-playing metadata and artwork

## Summary
One answer to "what is playing", whatever the source: title, artist, album and cover, over the API, as
a live event, in the app and in the TUI.

## Metadata
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase I2
- **Branch**: `feat/I2-now-playing`
- **Builds on**: D2 (ICY titles), D3, D4, D6 (receivers), D7 (`tags.rs`), J4 (Now playing)
- **Used by**: E1 (MQTT), K-track (MediaSession)

## Design
- `core::artwork::Artwork`: a checked picture. JPEG, PNG or WebP by its bytes, with limits on size and
  on the width and height its header gives. Never decoded by the daemon.
- `FileDecoder::cover()`, `NetStream::tags()`: from the file or stream itself. The engine puts both in its
  snapshot when it loads.
- Receivers: DLNA `albumArtURI`, AirPlay `SET_PARAMETER image/*`, Sendspin `artwork@v1` (the server
  sends the picture). `ReceiverHub` keeps the cover with the track.
- DLNA covers are fetched with the resolver that guards the audio, and a tighter rule
  (`may_fetch_cover`): the sender, the audio's host, or a public address. No redirects.
- `daemon::now_playing::now_playing(state, snapshot)` joins them. `GET /now-playing`,
  `GET /now-playing/artwork?id=` and the `now_playing` topic use it, and so can E1.
- App: the cover is fetched with the token and shown from a `blob:` address. None: nothing in its place.

## Tests
- Pictures: kinds, limits, cut-off headers, anything else. Covers in FLAC, MP3, M4A and Ogg fixtures.
- Sendspin: the transfer rules of the specification, and over a real WebSocket. AirPlay and DLNA against
  simulated senders. What may be fetched, by number, name and redirect.
- API, headers and fallbacks; the app's cover with a token, changing, missing and broken; TUI lines.
