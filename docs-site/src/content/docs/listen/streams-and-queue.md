---
title: Internet radio and the play queue
---

Audio Ninja can play internet radio and audio files over HTTP, and play a list of files
and streams one after another. Both go through the same rendering, processing and
outputs as a local file.

:::caution[Experimental]
Streams and the queue are tested against a local test server with Icecast-style
streams, in simulation only. Please report stations that don't play.
:::

## Play a radio station

In the app, paste the station's stream address under **Sources → Internet radio**, click
**Add**, then **Play**. The app keeps your stations on the device you added them on.

Through the API, give the daemon the station's stream address (the one a player such as VLC would open,
often ending in `.mp3`, `.aac` or `/stream`):

```bash
curl -X POST http://localhost:8080/api/v1/transport/load-url \
  -H 'Content-Type: application/json' \
  -d '{"url": "https://radio.example/stream.mp3"}'
curl -X POST http://localhost:8080/api/v1/transport/play
```

The daemon fetches the stream itself, so the address must work from the daemon's
computer. Playlist files (`.m3u`, `.pls`) are not read yet: open them in a text editor
and use the address inside.

Loading a stream replaces the file or live input that was loaded, and loading a file
replaces the stream.

### What you see while it plays

`GET /api/v1/transport/playback-status` (and the `transport` live event) has a `stream`
section:

| Field | Meaning |
|-------|---------|
| `state` | `connecting`, `buffering`, `playing`, `reconnecting`, `ended` or `failed` |
| `station` | The station's name, if it sends one |
| `title` | What's playing now, if the station sends it (ICY metadata, usually "Artist - Title") |
| `buffered_ms`, `buffer_ms` | Audio waiting to play, and how much is buffered before playing |
| `reconnects`, `underruns` | Times the connection was made again, and times the buffer ran dry |
| `last_error` | Why the connection last dropped |

The app, the TUI and [`GET /now-playing`](../api/reference.md#now-playing) split a title of the form
"Artist - Title" in two. Stations have no cover: what some send as an address for one is not
fetched. An Ogg or FLAC station's tags, and the tags and cover of a file played by its address, are
read when the stream connects.

### Buffer and reconnects

Playback starts once two seconds of audio have arrived. If the network can't keep up and
the buffer runs dry, playback pauses until it has two seconds again. Choose another
length with `buffer_ms` (200 to 30000) when loading: more rides out a poor connection,
less starts sooner.

When the connection drops, or the station stops sending, Audio Ninja connects again
after half a second, then waits longer each time (up to 8 s), and gives up after five
attempts in a row. A station that doesn't answer when you load it is reported after one
retry (within about 15 s), so a wrong address doesn't leave you waiting.

A stream can't be paused for long: the station keeps sending, and after the buffer is full
it may drop the connection, which then reconnects and carries on from what the station
sends now. A stream can't seek.

## Formats

These play from files and from streams:

| Format | Usually |
|--------|---------|
| MP3 | `.mp3`, most radio |
| AAC-LC | `.m4a`, `.aac`, radio sent as AAC |
| Ogg Vorbis | `.ogg` |
| Opus | `.opus` (mono, stereo, and up to 7.1) |
| FLAC | `.flac` |
| ALAC (Apple Lossless) | `.m4a` |
| WAV | `.wav` |

AAC is AAC-LC only: streams sent as HE-AAC (often labelled `aacp`) are not supported
yet: they are refused, or play without their high frequencies. If a station offers both MP3
and AAC+, use the MP3 one.

## The play queue

The queue holds files and stream addresses. When something the queue started ends, the
next item loads and plays. The app shows and changes it under
[Sources](../get-started/the-app.md#sources).

```bash
# Add a file and a station
curl -X POST http://localhost:8080/api/v1/queue -H 'Content-Type: application/json' \
  -d '{"file": "/home/me/music/one.flac"}'
curl -X POST http://localhost:8080/api/v1/queue -H 'Content-Type: application/json' \
  -d '{"url": "https://radio.example/stream.mp3", "title": "Morning radio"}'

# Play from the top, skip, go back
curl -X POST http://localhost:8080/api/v1/queue/play
curl -X POST http://localhost:8080/api/v1/queue/next
curl -X POST http://localhost:8080/api/v1/queue/previous
```

- A radio station never ends on its own, so the queue stays on it until you skip.
- A file loaded with `load-file`, or a stream loaded with `load-url`, is not part of the
  queue: when it ends, nothing else starts.
- Removing the item that is playing lets it play on, and the queue doesn't move on from
  it.
- The queue is kept in the setup file, so it is still there after a restart. It doesn't
  start playing by itself.

See the [API reference](../api/reference.md#play-queue) for moving and removing items.

To queue music by folder, with its tags, or a file from another device, see [Music library
and uploads](music-library.md).

## See also

- [Music library and uploads](music-library.md)
- [Live input](live-input.md)
- [Configuration](../reference/configuration.md)
- [Live events](../api/events.md)
