---
title: Add DLNA and Sonos speakers
---

Audio Ninja can play on DLNA/UPnP speakers and receivers ("renderers"), Sonos included. Each one is a [stereo
zone](stereo-zones.md): it plays a stereo mix of the whole room, some time behind it.

To play from your phone *to* Audio Ninja, see [Play from your phone](../listen/receivers.md).

:::caution[Status: tested in simulation only]
Tested with a simulated renderer that answers like a Sonos player. No real one has been tried, so names, formats and
delays may differ on yours.
:::

## What you need

- The renderer on the same network as the daemon's computer
- **A daemon that other devices can reach**, because the renderer fetches its sound from it:

  ```bash
  audio-ninja-daemon --bind 0.0.0.0
  ```

  If Audio Ninja runs in the background, as after an installer or a package, [write the option in its
  file](../get-started/background-service.md#give-it-options) instead, once. A second daemon can't start beside it.

  Other devices then need [the API token](../reference/configuration.md#remote-access-and-the-api-token) to control
  Audio Ninja. The renderer doesn't: it gets a link that works only from its own address
- A firewall on that computer that lets in TCP port 8080

## Add it

The daemon looks for renderers when it starts and once a minute.

In the app, open **Room** and turn the renderer on under **Stereo zones**. On the command line:

```bash
audio-ninja dlna search
audio-ninja dlna add Kitchen
```

The first command lists what it finds:

```text
sink (Stereo zone)                           name                 delay ms format  state
dlna:RINCON_000E58A0B1C201400_MR             Kitchen                  1800   auto  idle
```

It starts when music plays. While you pause or stop, it plays silence, so that it is ready to go on. `audio-ninja dlna
remove Kitchen`, or its switch in the app, stops it after a few seconds.

Renderers that you have used are saved, so they work again after a restart of the daemon.

## Check it worked

```bash
audio-ninja dlna list
```

shows `playing`, and what went wrong if it doesn't.

## Set the volume

```bash
audio-ninja dlna volume Kitchen         # show it
audio-ninja dlna volume Kitchen 40      # set it, 0 to 100
```

This is the renderer's own volume, on top of Audio Ninja's.

## Delay: line it up with your other speakers

Audio Ninja can't make a renderer play sooner, and it doesn't make the other speakers wait for one. It assumes that a
renderer stores 2 seconds of sound, sends 0.2 seconds of that early, and shows the rest as its delay: 1800 ms.

If yours stores more or less, say so. Then the number you see is right:

```bash
audio-ninja dlna delay Kitchen 2500
```

## Choose the format

The daemon asks the renderer what it plays and chooses FLAC, then WAV, then raw PCM. If it can't tell, it sends WAV.
To choose yourself:

```bash
audio-ninja dlna format Kitchen wav     # flac, wav, l16 or auto
```

A renderer that plays only MP3 can't be used.

## If something is wrong

- **The renderer isn't found** → the network keeps devices apart, such as a guest Wi-Fi, or a firewall drops the
  answers → put both on the same network, check the firewall, and search again.
- **"the daemon listens on this computer only"** → the renderer can't fetch its sound → start the daemon with `--bind
  0.0.0.0`.
- **It is on but silent** → it can't reach the daemon, or doesn't play the format → check the firewall, then try
  `audio-ninja dlna format Kitchen wav`. After 10 seconds without a listener the daemon tells it to start again by
  itself.
- **A Sonos player in a group doesn't start** → grouped players have not been tried → take it out of the group in the
  Sonos app.
- **You don't want the daemon to search** → start it with `--no-dlna-search`. Renderers that you have used still work.

For programs, see [DLNA in the API reference](../api/reference.md#dlna-renderers).
