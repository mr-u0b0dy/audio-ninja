---
title: Add Sendspin players
---

Audio Ninja can be a server for [Sendspin](https://www.sendspin-audio.com) players. Each player plays one speaker of
your layout, in time with the others.

To play what a Sendspin server such as Music Assistant sends, see [Play from Music Assistant or
Snapcast](../listen/music-servers.md).

:::caution[Status: tested in simulation only]
Tested on one computer, with players written for the tests and with aiosendspin 14.0.2, the library that Music
Assistant uses. No real Sendspin speaker has been tried. Please [report what works and what
doesn't](https://github.com/mr-u0b0dy/audio-ninja/issues).
:::

## What you need

- A Sendspin player on the same network
- A firewall on the daemon's computer that lets in TCP port 8927, and UDP port 5353 so that players and daemon find
  each other

## Start the daemon

```bash
audio-ninja-daemon --sendspin-port 8927
```

Players find the daemon, or the daemon finds them. A player that can't search needs the address
`ws://192.168.1.20:8927/sendspin`, with the address of your daemon's computer.

If Audio Ninja runs in the background, as after an installer or a package,
[write the option in its file](../get-started/background-service.md#give-it-options) instead, once. A second daemon
can't start beside it. In a terminal, give it each time.

## Pair with a player

The connection is always encrypted, but only pairing makes sure that each side talks to the right one. Some players
play without it. The others are listed as "needs pairing", and stay silent until you pair them.

Pair only while you are at the player, with a code that you see or hear there yourself.

In the app, open **Settings → Sendspin players** and press **Pair**. The section is there once a player has been
found. On the command line:

```bash
audio-ninja sendspin list
audio-ninja sendspin pair Kitchen
```

What comes next depends on the player:

- **It shows or says six digits**: type them. You may have to start pairing on the player too, for example by holding
  a button. After a wrong code it gives new ones.
- **It has eight digits printed on it**: type those.
- **It has a token**, a long text that starts with `SP:0`: press **Use a token** in the app, or add `--pairing-token`
  and the token to the command. Audio Ninja can't read it from a QR code, so paste the text.

Pairings are kept when the daemon restarts, in `sendspin-pairings` next to the [setup
file](../reference/configuration.md#the-setup-file). **Unpair** in the app, or `audio-ninja sendspin unpair Kitchen`,
ends one.

## Assign speakers

In the app, open **Room**, press what a speaker plays on, choose the player and press **Save wiring**.

On the command line, copy the player's long id from the list. A player is always on channel 0:

```bash
audio-ninja sinks list
audio-ninja layout set stereo
audio-ninja routing set FL=cpal:default@0 FR=sendspin:<player id>@0
```

The wiring is saved. A player that goes away keeps its place, and plays again when it comes back. When nothing is
wired to it, the player is free for others.

## Check it worked

Pause the music, then `audio-ninja routing tone FR` plays a tone on that player only.

## If something is wrong

- **"needs pairing"** → the player only plays for servers it knows → pair it as above.
- **"needs pairing again"** in **Room**, "has to be paired again" in `sendspin list` → the player was reset and has
  forgotten Audio Ninja → pair it once more.
- **No player is found** → searching is blocked, or the daemon runs with `--no-mdns` → give the player the daemon's
  address.
- **"lists no format Audio Ninja produces"** → the player takes neither PCM nor FLAC at 44.1 or 48 kHz → it can't be
  used yet.
- **All players see a new server after each start** → the daemon runs with `--no-config`, which keeps nothing → start
  it without that option.

[Network protocols](protocols.md#sendspin) has the details of what is supported. Volume, mute and titles aren't sent
to players yet.

Sendspin is a trademark of the Open Home Foundation. Audio Ninja is not affiliated with or endorsed by it.
