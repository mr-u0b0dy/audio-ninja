---
title: Google Cast speakers
---

Audio Ninja can play your room on Google Cast devices: Nest and Google Home speakers and
displays, Chromecast, TVs with Google Cast, and speaker groups. Each one is a **stereo zone**: it
plays the whole layout folded into two channels, next to your other speakers. It does not get
speakers routed to it one by one, and it plays a few seconds behind them.

:::tip[Tested in simulation / loopback only]
Google Cast support is tested against a simulated device that speaks the Cast protocol and
fetches its stream on the same machine. It has not been tried on a real device yet, so delays,
formats and groups on yours may differ.
:::

## What you need

- **Network access for the daemon.** A Cast device fetches its audio from the daemon over HTTP, so
  the daemon must listen beyond this computer: start it with `--bind 0.0.0.0` (or set `bind` under
  `[api]` in the setup file). That turns on remote access, and API calls from other devices then
  need the API token (see [Remote access](../reference/configuration.md#remote-access-and-the-api-token)). The
  Cast device itself does not: its stream URL carries a token. If the daemon listens on this
  computer only, devices are still found, but they cannot play, and the API and CLI say so when you
  add one.
- The device on the same network, with multicast (mDNS) allowed between them.

```bash
audio-ninja-daemon --bind 0.0.0.0
```

No Google account or app is involved. The device itself may need the internet to start its media
player, which it loads from Google.

## Find devices

The daemon notices devices as they announce themselves. To listen again for a few seconds:

```bash
audio-ninja cast search
```

```text
name                 device id                         delay ms format  state
Den                  5f9ec1b3ed5979bb4530745bdbe1f4a0      2800   auto  idle
Downstairs (group)   0c5a7e41-9c4e-4a35-8a4b-51e7f3a5a5f0   2800   auto  idle
```

They also appear in `audio-ninja sinks list` as `cast (Stereo zone)`.

## Play your room on one

Turn its switch on under **Room → Stereo zones** in the app, or:

```bash
audio-ninja cast add Den
```

This adds `cast:<device id>` to the stereo zones (the same as `POST /api/v1/zones`). When audio
plays, the daemon starts the media player on the device and gives it its stream. When you take it out of the zones
(`audio-ninja cast remove Den`), the player is stopped a few seconds later. While the transport is
stopped but the zone stays, the device plays silence, so it keeps the connection.

If the connection drops, or the device stops fetching the stream, the daemon starts it again; if the
device does not answer, it retries with a growing pause. `audio-ninja cast list` shows each device's
state and its last error.

Devices you have used are saved in the setup, so a saved zone works after a restart even before the
device is found again.

## When someone else casts to it

A Cast device plays one thing at a time. If someone casts something else to it, asks it for music,
or stops it from the Google Home app, Audio Ninja leaves it alone, and `audio-ninja cast list` shows
`taken_over`. To take it back:

```bash
audio-ninja cast start Den
```

Switching its zone off and on does the same.

## Speaker groups

Groups and stereo pairs made in the Google Home app show up as devices of their own, marked
`(group)`. The speakers in a group keep in time with each other by themselves; the group as a whole
plays behind the room like any Cast device. One of its speakers answers for the group, and when that
changes the daemon follows.

Any device with the link to a group's stream can listen to it, as with an
[HTTP stream](http-stream.md): how the speakers of a group fetch it is not documented, so the link is
not tied to one of them. The link for a single device works only from its own address.

## Delay: seconds behind your other speakers

Cast devices buffer several seconds of a stream before they play it, and nothing can make them
hurry. **A Cast device is fine for another room, and not for sound in the same room or for video.**

The daemon assumes **3000 ms**, which is a guess until real devices have been measured. Up to 200 ms
of it is made up by sending audio early; the rest is the device's delay behind your other outputs
(`latency_ms`, and `device_latency_ms` in `GET /api/v1/sinks`). To correct it for a device:

```bash
audio-ninja cast delay Den 4500
```

This only changes what the daemon assumes and reports; the device buffers as it always does.
Delaying the other outputs to match is not done automatically yet.

## Format

Devices get 16-bit WAV. FLAC sounds the same and uses about half the network traffic:

```bash
audio-ninja cast format Den flac     # wav, flac or auto (wav)
```

## Volume

```bash
audio-ninja cast volume Den         # show
audio-ninja cast volume Den 40      # set, 0-100
```

This is the device's own volume, separate from Audio Ninja's. Some devices plugged into a TV or
receiver have a fixed one.

## Security

Cast devices sign their own certificates, so the connection to them is encrypted, but the daemon
cannot prove which device answers. All it sends is the link to that device's stream and the volume.

## API

`GET /api/v1/cast`, `POST /api/v1/cast/search`, `GET|POST /api/v1/cast/{id}` (buffering and format),
`POST /api/v1/cast/{id}/start`, `GET|POST /api/v1/cast/{id}/volume`; see the
[API reference](../api/reference.md#google-cast-devices).

## Turning discovery off

`--no-cast-search` stops the daemon from looking for devices. Devices saved in the setup can still be
used.
