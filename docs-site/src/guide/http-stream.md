# HTTP audio streams

Audio Ninja can serve what it plays as an HTTP stream: a URL that a player fetches. Use it
for speakers and apps that can only pull a stream, such as VLC, `ffplay` or a smart speaker
that plays internet radio. Later, the DLNA and Google Cast outputs will use the same stream
to reach those speakers.

::: tip Tested in simulation / loopback only
The stream is tested with `curl`, `ffprobe` and decoders on the same machine. It has not been
measured on real speakers yet.
:::

## What you need

- A running daemon that the player can reach: start it with `--bind 0.0.0.0` (or the
  computer's address) so other devices on your network can connect. That turns on remote
  access: API calls from other devices, `/api/v1/streams` and `/api/v1/zones` included, then
  need the API token (see [Remote access](configuration.md#remote-access-and-the-api-token)).
  Stream URLs don't: players use the stream token in the URL.
- A player that can open an HTTP URL (WAV, FLAC or raw 16-bit PCM).

## Make a stream

Give the daemon a stream name when it starts:

```bash
audio-ninja-daemon --bind 0.0.0.0 --http-stream kitchen
```

or make one through the API (it is then saved in your setup):

```bash
curl -X POST http://127.0.0.1:8080/api/v1/streams \
  -H 'Content-Type: application/json' -d '{"name": "kitchen"}'
```

The stream is a new output, `http:kitchen`.

## Play your room on it (a stereo zone)

An HTTP stream is a **stereo zone**: it carries your whole layout folded into two channels,
so a speaker that can only play stereo still plays everything. You don't route speakers to
it one by one; you add it to the zones:

```bash
curl -X POST http://127.0.0.1:8080/api/v1/zones \
  -H 'Content-Type: application/json' -d '{"zones": ["http:kitchen"]}'
```

The front speakers go to their own side at full level; the centre, surrounds and heights go
to their side at −3 dB; the LFE channel is left out. Your other outputs keep playing as
before.

## Open the stream in a player

List the stream's URLs (each carries a token):

```bash
curl http://127.0.0.1:8080/api/v1/streams
```

Then open one of the `urls` in your player, for example:

```bash
ffplay "http://192.168.1.20:8080/stream/http:kitchen.flac?t=4f1c…"
```

| Ending | What you get |
|---|---|
| `.wav` | 16-bit WAV, the most widely supported |
| `.flac` | 16-bit FLAC, about half the bandwidth |
| `.l16` | raw 16-bit PCM (`audio/L16`), for DLNA renderers |

While nothing plays, the stream carries silence, so the player stays connected. If the
player drops, it can open the same URL again. When the daemon switches sample rate (a file
at another rate), the connection ends and the player has to reconnect.

## Delay

Players buffer what they fetch before they play it, so a stream is heard later than your
other outputs. Tell the daemon how much the player buffers (`buffer_ms`, default 1000 ms)
when you make the stream:

```json
{ "name": "kitchen", "buffer_ms": 2000 }
```

Audio goes out up to 200 ms early to make up for part of it. `GET /api/v1/streams` shows
the rest as `latency_ms`: how long after your other outputs the stream is heard. The same
number is the sink's `device_latency_ms` in `GET /api/v1/sinks`.

## Who can listen

Anyone with a stream URL can listen: the token in the URL is the only check. Treat a URL like
a password, and remove the stream (`DELETE /api/v1/streams/kitchen`) to stop it. The token
changes each time the daemon starts.

## Check it worked

```bash
ffprobe "http://127.0.0.1:8080/stream/http:kitchen.wav?t=4f1c…"
```

shows `pcm_s16le, 48000 Hz, stereo` (or the rate of what is playing). In
`GET /api/v1/streams`, `clients` counts the players connected now.

## Limits

- MP3 is not offered: there is no permissively licensed MP3 encoder.
- Only 200 ms of a player's buffering is made up for; with longer buffers, the stream plays
  behind the rest of the room by `latency_ms`.
- The stereo fold-down is chosen from speaker names (`FL`, `SR`, `TFL`, …) until layouts give
  every speaker a position.
