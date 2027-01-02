---
title: Play on anything that opens a web address
---

Audio Ninja can offer what it plays as a web address. Any player that opens one can then join in: VLC, a phone, or a
speaker for internet radio. It is a [stereo zone](stereo-zones.md): it plays a stereo mix of the whole room, about a
second behind it.

For [DLNA and Sonos](dlna.md) and [Google Cast](google-cast.md) speakers you don't need this page: Audio Ninja starts
those by itself.

:::caution[Status: tested in simulation only]
Tested with `curl`, `ffprobe` and decoders on the same computer, not with real speakers.
:::

## What you need

- A player that opens a web address with WAV or FLAC
- `curl`, because neither the app nor the command line shows the addresses yet
- If the player is on another device, a daemon that other devices can reach. The steps below start one. Other devices
  then need [the API token](../reference/configuration.md#remote-access-and-the-api-token) to control Audio Ninja, but
  not to listen to a stream

## 1. Make a stream

Give it a name when you start the daemon:

```bash
audio-ninja-daemon --bind 0.0.0.0 --http-stream kitchen
```

If Audio Ninja runs in the background, as after an installer or a package, [write the options in its
file](../get-started/background-service.md#give-it-options) instead, once. A second daemon can't start beside it.

Or make one while it runs, which is then saved with your setup:

```bash
curl -X POST http://127.0.0.1:8080/api/v1/streams \
  -H 'Content-Type: application/json' -d '{"name": "kitchen"}'
```

## 2. Turn it on

In the app, open **Room** and turn **kitchen** on under **Stereo zones**. Or:

```bash
curl -X POST http://127.0.0.1:8080/api/v1/zones \
  -H 'Content-Type: application/json' -d '{"zones": ["http:kitchen"]}'
```

This replaces the list of zones, so name all that you want.

## 3. Open it in the player

On the daemon's computer, list the addresses:

```bash
curl http://127.0.0.1:8080/api/v1/streams
```

Take one from `urls`, and put the computer's own address in place of `127.0.0.1`:

```bash
ffplay "http://192.168.1.20:8080/stream/http:kitchen.flac?t=4f1c…"
```

| Ending | What you get |
|---|---|
| `.wav` | 16-bit WAV, which most players know |
| `.flac` | 16-bit FLAC, about half the data |
| `.l16` | Raw 16-bit PCM, for DLNA renderers |

There is no MP3.

:::note[Treat the address like a password]
Whoever has it can listen. The part after `t=` changes each time the daemon starts, so a player that has saved the
address needs the new one then.
:::

This ends a stream that you made with `curl`:

```bash
curl -X DELETE http://127.0.0.1:8080/api/v1/streams/kitchen
```

## Check it worked

```bash
ffprobe "http://127.0.0.1:8080/stream/http:kitchen.wav?t=4f1c…"
```

shows a stream of `pcm_s16le, 48000 Hz, 2 channels`, or the rate of what plays. While nothing plays, the stream is
silent but goes on. In the list of streams, `clients` says how many players are connected.

## Set the delay

Players store some sound before they play it. Audio Ninja assumes one second, sends 0.2 seconds of that early, and
shows the rest as the delay. It can't make the player faster. If yours stores more, say so when you make the stream,
and the number you see is right:

```bash
curl -X POST http://127.0.0.1:8080/api/v1/streams \
  -H 'Content-Type: application/json' -d '{"name": "garden", "buffer_ms": 2000}'
```

## If something is wrong

- **The player can't connect** → the daemon listens on its own computer only, or a firewall is in between → start it
  with `--bind 0.0.0.0`, and let in TCP port 8080.
- **"the stream token is missing, wrong or expired"** → the daemon was started again → list the addresses again.
- **The player stops between two songs** → the sample rate changed, which ends the connection → open the address
  again. In a [queue](../listen/queue.md#from-one-song-into-the-next), the rate mostly stays the same from song to song.
- **The stream is silent** → its zone is off, or nothing plays → turn it on as in step 2.
