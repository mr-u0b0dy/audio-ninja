---
title: Add Snapcast speakers
---

Audio Ninja can be a Snapcast server. Each Snapcast client, such as `snapclient` on a Raspberry Pi, plays one speaker
of your layout, in time with the others.

To play what *another* Snapcast server sends, see [Play from Music Assistant or Snapcast](../listen/music-servers.md).

:::caution[Status: tested in simulation only]
Tested with the standard `snapclient` 0.27.0 (all formats) and 0.35.0 (PCM) on one Linux computer, without real
speakers. The clients that other projects make for the ESP32 have not been tried. Audio Ninja has
[firmware of its own](esp32.md) for those boards.
:::

## What you need

- `snapclient` on each speaker. Many Linux distributions have a package for it
- A firewall on the daemon's computer that lets in TCP port 1704, and UDP port 5353 so that clients find it by
  themselves
- A network you trust. Anyone on it can connect a client and listen: there is no password

## Start the server

```bash
audio-ninja-daemon --snapcast-port 1704
```

If Audio Ninja runs in the background, as after an installer or a package,
[write the option in its file](../get-started/background-service.md#give-it-options) instead, once. A second daemon
can't start beside it. In a terminal, give it each time.

## Connect each speaker

On each speaker, start the client with a name that stays the same:

```bash
snapclient --hostID living-left tcp://192.168.1.20:1704
```

Before version 0.32, `snapclient` takes the address in another way. Ubuntu 24.04 has such a version:

```bash
snapclient --hostID living-left --host 192.168.1.20
```

Without `--hostID`, the client uses its network card's address, which changes between cable and Wi-Fi. Without the
server's address, it looks for one by itself. On Linux that needs the Avahi service.

## Assign speakers

In the app, open **Room**, press what a speaker plays on, choose the client and press **Save wiring**. The app shows
clients by their computer's name.

On the command line, a client is always on channel 0:

```bash
audio-ninja layout set 5.1
audio-ninja routing set \
  FL=cpal:default@0 FR=cpal:default@1 C=cpal:default@2 LFE=cpal:default@3 \
  SL=snapcast:living-left@0 SR=snapcast:living-right@0
```

Take the names of the computer's own outputs from `audio-ninja sinks list`: `cpal:default` is one on Linux.

The wiring is saved. A speaker that you switch off keeps its place, and plays again when it comes back.

## Check it worked

```bash
audio-ninja sinks list
```

lists `snapcast:living-left`. Pause the music, then `audio-ninja routing tone SL` plays a tone on that speaker only.

## Save bandwidth: FLAC and Opus

A client gets uncompressed sound (PCM) unless you choose something else for it, in the app with **Sent as** in its
wiring, or:

```bash
audio-ninja sinks codec snapcast:living-left opus
```

| Codec | For each client, at 48 kHz | Sound |
|---|---|---|
| `pcm`, the default | About 780 kbit/s | Lossless |
| `flac` | About 500 kbit/s, less for quiet music | Lossless |
| `opus` | About 110 kbit/s | Lossy, 96 kbit/s for one channel |

The numbers were measured in a test with music-like sound. You can change the codec while music plays, after a short
gap.

## Set the level and the delay

- **Level**: set the speaker's trim in **Room**. Audio Ninja sends every client full volume and ignores what a client
  reports.
- **A speaker that sounds late**, because its amplifier takes time: tell the client with `snapclient --latency <ms>`,
  or delay the other speakers in **Room**. [Measure it](measure-sync.md) to know by how much.

## If something is wrong

- **The client isn't in `sinks list`** → it can't reach the daemon → try it with the server's address, and check the
  firewall.
- **"BrowseAvahi - Failed to create client: Daemon not running"** → the client looks for a server but Avahi doesn't
  run, or the client is older than 0.32 and ignored the address → give the address with `--host`.
- **You want a stereo pair from one computer** → a client plays one channel → start it twice, the second time with
  `--instance 2`. That one is called `snapcast:living-left#2`.
- **Snapweb, or Home Assistant's Snapcast integration, doesn't work** → Audio Ninja doesn't have Snapcast's control
  interface → use the app, or [Home Assistant](../home-assistant.md) with Audio Ninja itself.

[Network protocols](protocols.md#snapcast) has the details of what is supported.
