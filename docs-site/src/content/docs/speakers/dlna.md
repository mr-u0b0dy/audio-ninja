---
title: DLNA and Sonos speakers
---

Audio Ninja can play your room on DLNA/UPnP speakers and receivers ("renderers"), Sonos
included. Each one is a **stereo zone**: it plays the whole layout folded into two channels,
next to your other speakers. It does not get speakers routed to it one by one.

To play from your phone *to* Audio Ninja, see [Play from your phone](../listen/receivers.md).

:::tip[Tested in simulation / loopback only]
DLNA support is tested against a simulated renderer that answers like a Sonos player and
fetches its stream over HTTP on the same machine. It has not been tried on real speakers yet,
so names, formats and delays on your devices may differ.
:::

## What you need

- **Network access for the daemon.** A renderer fetches its audio from the daemon over HTTP,
  so the daemon must listen beyond this computer: start it with `--bind 0.0.0.0` (or set
  `bind` under `[api]` in the setup file). That turns on remote access, and API calls from
  other devices then need the API token (see
  [Remote access](../reference/configuration.md#remote-access-and-the-api-token)). The renderer itself does
  not: its stream URL carries a token that only its address can use. If the daemon listens on
  this computer only, renderers are still found, but they cannot play, and the API and CLI say
  so when you add one.
- The renderer on the same network, with multicast (SSDP) allowed between them.

```bash
audio-ninja-daemon --bind 0.0.0.0
```

## Find renderers

The daemon searches for renderers when it starts and every minute. To search now:

```bash
audio-ninja dlna search
```

```text
sink (Stereo zone)                           name                 delay ms format  state
dlna:RINCON_000E58A0B1C201400_MR             Kitchen                  1800   auto  idle
```

They also appear in `audio-ninja sinks list` as `dlna (Stereo zone)`, and in the app's output
lists marked "Stereo zone".

## Play your room on one

```bash
audio-ninja dlna add Kitchen
```

This adds `dlna:<udn>` to the stereo zones (the same as `POST /api/v1/zones`, or its switch under
**Room → Stereo zones** in the app). When audio
plays, the daemon tells the renderer to play its stream (`SetAVTransportURI` and `Play`).
When you take it out of the zones (`audio-ninja dlna remove Kitchen`), the renderer is
stopped a few seconds later. While the transport is stopped but the zone stays, the renderer
plays silence, so it keeps the connection.

If a renderer drops the stream or does not fetch it, the daemon starts it again; if the
renderer does not answer, it retries with a growing pause. `audio-ninja dlna list` shows each
renderer's state and its last error.

Renderers you have used are saved in the setup, so a saved zone works after a restart even
before the renderer is found again.

## Delay: line it up with your other speakers

Renderers buffer what they fetch before they play, often for one to a few seconds. The daemon
assumes **2000 ms**. Up to 200 ms of that is made up by sending audio early; the rest is the
renderer's delay behind your other outputs (`latency_ms`, and `device_latency_ms` in
`GET /api/v1/sinks`).

If the renderer plays behind or ahead of the rest of the room, tune its buffering:

```bash
audio-ninja dlna delay Kitchen 2500
```

This only changes what the daemon assumes and reports; the renderer buffers as it always does.
Delaying the other outputs to match a renderer is not done automatically yet.

## Format

The daemon asks the renderer which formats it takes and picks FLAC, then WAV, then raw 16-bit
PCM (`audio/L16`). If it cannot tell, it uses WAV. To choose:

```bash
audio-ninja dlna format Kitchen wav     # flac, wav, l16 or auto
```

MP3 is not offered: there is no permissively licensed encoder. Some renderers only play MP3
from a URL; those cannot be used yet.

## Volume

```bash
audio-ninja dlna volume Kitchen         # show
audio-ninja dlna volume Kitchen 40      # set, 0-100
```

This is the renderer's own volume (UPnP RenderingControl), separate from Audio Ninja's volume.

## Sonos notes

- A Sonos player is listed by its room name. Grouped Sonos players have not been tried; if a
  grouped player does not start, ungroup it in the Sonos app.
- Sonos speakers add their own buffering; tune the delay as above.

## API

`GET /api/v1/dlna`, `POST /api/v1/dlna/search`, `GET|POST /api/v1/dlna/{udn}` (buffering and
format), `GET|POST /api/v1/dlna/{udn}/volume`; see the [API reference](../api/reference.md#dlna-renderers).

## Turning discovery off

`--no-dlna-search` stops the daemon from searching. Renderers saved in the setup can still be
used.
