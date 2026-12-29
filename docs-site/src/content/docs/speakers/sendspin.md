---
title: Sendspin players
---

Audio Ninja can act as a server for [Sendspin](https://www.sendspin-audio.com) players.
To play music *from* a Sendspin server such as Music Assistant instead, see
[Play from Music Assistant or Snapcast](../listen/music-servers.md).

Each connected player becomes a one-channel output, `sendspin:<player id>`, which you
route a speaker of your layout to, as with [Snapcast speakers](snapcast.md) and
[network speakers](network-speakers.md).

:::caution[Experimental]
This support is written from the Sendspin specification (core version 1, commit `ab78a8f`).
It is tested on one computer, with players written for those tests and with players of
aiosendspin 14.0.2, the library that Music Assistant uses, but not yet with real speakers.
Please report what works and what doesn't.
:::

## Start the daemon

```bash
audio-ninja-daemon --sendspin-port 8927
```

- Players that find servers themselves connect to `ws://<this machine>:8927/sendspin`.
  The daemon announces itself over mDNS as `_sendspin-server._tcp`.
- The daemon also looks for players that wait to be found (`_sendspin._tcp`) and
  connects to them, and reconnects when they drop.
- `--sendspin-bind` limits the interfaces it listens on (default: all). `--no-mdns`
  turns off both the announcement and the search: then players must be told the address.

Your firewall must let players reach TCP 8927 (and UDP 5353 for mDNS).

The daemon keeps its Sendspin identity in `sendspin-key` next to the setup file, so
players recognise it after a restart. With `--no-config` it makes a new one each start.

## Pair with a player

Connections are always encrypted, but only a pairing makes sure that each side talks to the
right one. A player that takes any server (**unpaired access**) plays without it. Any other
player is listed as "needs pairing" and plays nothing until you pair it.

In the app, open **Settings → Sendspin players** and press **Pair**. Or:

```bash
audio-ninja sendspin list
audio-ninja sendspin pair Kitchen
```

Then follow what the player says. There are three ways, and each player has its own:

- **It shows or speaks six digits.** You may have to start pairing on the player too, such as
  by holding a button. Type the digits. After a wrong code the player gives new ones.
- **Eight digits are printed on it.** Type those.
- **It has a token**, a long text that starts with `SP:0`. Press **Use a token**, or use
  `audio-ninja sendspin pair Kitchen --pairing-token SP:0…`. Reading it from a QR code is not
  built; paste the text.

Pair only while you are at the player, with a code that you see or hear there yourself.

The daemon keeps the pairings in `sendspin-pairings` next to the setup file, readable by you
only, so they last over a restart. If a player was reset, it is listed as "needs pairing
again". `audio-ninja sendspin unpair Kitchen`, or **Unpair** in the app, ends a pairing on both
sides if the player is connected.

A connected player is idle until you route a speaker to it. When you unroute it, it is
released again.

## Route a speaker to it

```bash
audio-ninja sinks list
audio-ninja layout set stereo
audio-ninja routing set FL=cpal:default@0 FR=sendspin:<player id>@0
```

The player id is long (it is the player's public key): copy it from `sinks list`.

Or open **Room** in the app, press what a speaker plays on and pick the player. Routes to a
player are kept while it is away; it plays again when it reconnects.

## What is supported

| | |
|---|---|
| Connections | both directions; mDNS announcement and search |
| Encryption | Noise `KKpsk2`, both cipher suites |
| Pairing | code shown or spoken by the player, printed code, token |
| Roles | `player@v1` only; other roles are never activated |
| Audio | FLAC or PCM, 16- or 24-bit, mono or stereo (the channel on both sides), at 44.1 or 48 kHz (files at other rates are resampled); the player's preferred format, else the first it lists that Audio Ninja produces |
| Timing | clock sync answered on the daemon clock; audio sent 300 ms ahead in 20 ms chunks, more when a player asks for a larger buffer (up to 450 ms; a player needing more is listed with the reason) |

Not yet supported: QR codes for pairing, Opus, volume and mute control, metadata, artwork, and the
controller and visualizer roles. A player that lists no FLAC or PCM format at 44.1 or
48 kHz is not activated, and is listed with the reason.

Sendspin is a trademark of the Open Home Foundation. Audio Ninja is not affiliated with
or endorsed by it.
