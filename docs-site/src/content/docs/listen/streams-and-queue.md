---
title: Play internet radio
---

Play a radio station, or an audio file from a web address, on all your speakers.

:::caution[Status: tested in simulation only]
Tested with a test station on the same computer, which was cut off and came back. No real station has been tried. If one
doesn't play, please tell us.
:::

## What you need

- The daemon [running](../get-started/quick-start.md), on a computer that can reach the station: the daemon fetches the
  stream, not your phone or browser
- The address of the station's stream. It often ends in `.mp3`, `.aac` or `/stream`, and the station's website or a
  station directory usually has it

A link to the station's playlist file (`.m3u`, `.m3u8` or `.pls`) works as well: the address of the stream is inside, and
Audio Ninja [takes it from there](#playlist-links).

## Play a radio station

In the app, open **Sources → Internet radio**, paste the address and click **Add**, then **Play**. The station's name
shows once it has played. The app keeps the list on the device you added it on.

Or through the API:

```bash
curl -X POST http://localhost:8080/api/v1/transport/load-url \
  -H 'Content-Type: application/json' \
  -d '{"url": "https://radio.example/stream.mp3"}'
curl -X POST http://localhost:8080/api/v1/transport/play
```

The first call answers when enough of the stream has arrived to play it, or says why it can't. There is no command for
it in `audio-ninja` yet.

## Check it worked

**Now playing** shows the station's name or, if the station sends them, the artist and title of what is on. Radio has no
 covers.

### What you see while it plays

`GET /api/v1/transport/playback-status` has a `stream` section that says how the connection is doing:

| Field | Meaning |
|---|---|
| `state` | `connecting`, `buffering`, `playing`, `reconnecting`, `ended` or `failed` |
| `station` | The station's name, if it sends one |
| `title` | What is on now, if the station says, usually as "Artist - Title" |
| `buffered_ms`, `buffer_ms` | Sound waiting to be played, and how much is collected before it starts |
| `reconnects`, `underruns` | How often it connected again, and how often it ran out of sound |
| `last_error` | Why the connection was lost last |

## Formats

MP3, AAC-LC, Ogg Vorbis, Opus, FLAC and WAV. **AAC+ doesn't play properly**: it is refused, or plays without its high
frequencies. If a station offers both, take the MP3 stream. [Audio formats](formats.md) has the details, also for files.

## Playlist links

Many stations only give a link that ends in `.m3u` or `.pls`. Paste it like the address of a stream. Audio Ninja tries the
addresses inside one after another, up to eight, and plays the first that answers. It reads the playlist again whenever
it has to reconnect.

- **A playlist of songs** plays only its first song. Put songs in the [play queue](queue.md) one by one instead.
- **An `.m3u8` is often something else**, the index of an HLS stream, which Audio Ninja can't play. It says so then. Look
  for an MP3 or AAC address of the same station.
- **A playlist file on your computer** can't be opened, only one with a web address.
- **Apps that play to Audio Ninja** over [DLNA](receivers.md) have to send the address of the stream itself.

## Buffer and reconnects

Two seconds of sound are collected before it starts, and again whenever it runs out. With a poor connection, collect
more: add `buffer_ms` when you load the stream, from 200 to 30000.

```bash
curl -X POST http://localhost:8080/api/v1/transport/load-url \
  -H 'Content-Type: application/json' \
  -d '{"url": "https://radio.example/stream.mp3", "buffer_ms": 10000}'
```

When the connection is lost, or nothing arrives for 15 seconds, Audio Ninja connects again after half a second. It
waits longer after each failure, up to 8 seconds, and gives up after five failed tries in a row. When you load an
address that doesn't work, it tries only once more, so that you don't wait long.

You can pause, but not for long: many stations drop a listener who stops taking their stream. It then goes on with what
is on air. You can't go back or forward.

## The play queue

Stations can be in the [play queue](queue.md) too, next to files.

## If something is wrong

- **"no suitable format reader found"** or **"the address leads to a web page"** → it isn't the address of the stream →
  look for it on that page.
- **"this station sends HLS"** → its `.m3u8` is no list of addresses → look for an MP3 or AAC stream.
- **"missing moov atom"** → it is an `.m4a` file that can't be played while it arrives →
  [move its index](formats.md#m4a-and-mp4-from-a-web-address).
- **"the server did not answer"**, or "the server answered 404 Not Found" → the address is wrong or the station is off
  → try it in another player on the daemon's computer.
- **Very old SHOUTcast servers** (version 1) don't work, because they don't answer as web servers do.
