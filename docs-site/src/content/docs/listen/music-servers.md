---
title: Play from Music Assistant or Snapcast
---

Audio Ninja can be one of the players of a music server in your home, and play its music on your
whole layout. There are two ways in:

| Receiver | For | Who connects |
|----------|-----|--------------|
| `sendspin` | [Music Assistant](https://www.music-assistant.io) and other Sendspin servers | The server finds Audio Ninja and connects to it |
| `snapcast` | A Snapcast server (`snapserver`), also one that Music Assistant plays to | Audio Ninja connects to the server |

This is the other direction from [Snapcast speakers](../speakers/snapcast.md) and
[Sendspin players](../speakers/sendspin.md), where Audio Ninja is the server and sends sound to speakers.

:::tip[Tested in simulation / loopback only]
Snapcast is tested with the stock snapserver 0.27.0 on one computer. Its PCM and FLAC (16 and
24-bit) arrived bit for bit. Sendspin is tested with Audio Ninja's own server, with a test
server written from the specification, and with aiosendspin 14.0.2, the library that Music Assistant
uses: pairing and playing. **The Music Assistant app itself has not been tried yet**, and
neither have real speakers in step with others in the house.
:::

## Music Assistant (Sendspin)

Turn it on in the app under **Sources → Phones and apps**, or with:

```bash
audio-ninja receivers enable sendspin --name "Living room"
```

The server should then list "Living room" as a player. The player listens on TCP port 8928. It
takes stereo at 48 kHz, as FLAC, PCM or Opus.

- The connection is encrypted, but until you [say otherwise](#pair-and-keep-others-out), **any
  device on your local network can play to it** and change the volume while the receiver is on.
- When two servers want to play, the one that plays goes first, and after that the one that
  played last. The daemon remembers which that was.
- The title, artist, album and cover show in the app when the server sends them. The server sends the
  cover itself, so the daemon fetches nothing.

### Pair, and keep others out

Pairing makes sure that the server is yours, and lets you keep every other one out.

1. In the app, open **Settings → Play from a phone** and press **Pair a server** under Sendspin.
2. Within five minutes, pair the player in the server. The app then shows six digits.
3. Type them into the server.
4. Turn on **Only paired servers can play**.

Or, in a terminal:

```bash
audio-ninja receivers pair              # shows the code and waits
audio-ninja receivers only-paired on
audio-ninja receivers forget "Music Assistant"
```

- After a wrong code there is a new one. Five minutes after you pressed the button, or as soon as a
  server is paired, no other can pair.
- Stop the music first if you pair a second server: while one plays, others can't pair. What plays
  without a pairing is silent while the code is up.
- A server can also take a **token** in place of the code. It works at any time, for anyone who has
  it, so keep it like a password. The app shows it under **Pair with a token instead**, and
  `audio-ninja receivers pair --show-token` prints it.
- The last 32 servers are remembered, over restarts too.

## Snapcast

```bash
audio-ninja receivers enable snapcast --name "Living room"
```

It connects to the first Snapcast server that it finds on your network (over mDNS). To choose one:

```bash
audio-ninja receivers enable snapcast --server 192.168.1.5        # port 1704
audio-ninja receivers enable snapcast --server music.local:1705
audio-ninja receivers enable snapcast --server ""                 # look for one again
```

`audio-ninja receivers list` shows whether it is connected. When the server goes away, it tries
again, at first after a second and then up to every 30 seconds. The server shows the name you gave
it and remembers it by an id that stays the same.

- It plays PCM, FLAC and Opus streams. **Ogg streams are not supported**: set `codec = flac` (the
  usual one), `opus` or `pcm` in the server's settings.
- Snapcast has no passwords or encryption. Without `--server`, any device on your network that
  announces a Snapcast server can be the one it plays from.
- If the daemon is a Snapcast server too (`--snapcast-port`), it does not connect to itself.

## What both do

- **Volume and mute** are Audio Ninja's own, for everything it plays, and are saved. The server's
  slider moves it, and changing it on Audio Ninja moves the server's slider.
- **When something is already playing**, the last to start takes over, unless you
  [choose otherwise](receivers.md#when-something-is-already-playing). Anything you play on Audio
  Ninja itself takes over from the server. To go back, stop the music on the server and start it
  again.
- **Pausing on Audio Ninja does not pause the server.** What it sends meanwhile is skipped.
- **In step with other players**: the server says when each sound is to be heard, and Audio Ninja
  keeps to that for a sound card on the daemon's computer. Outputs that add a delay of their own
  (network speakers, stereo zones) are heard that much later. This has not been measured.
- Both are off until you turn them on, and the settings are kept. They work on the local network
  only.

If you use a firewall on the daemon's computer, allow these from your local network:

| Receiver | TCP | UDP |
|----------|-----|-----|
| Sendspin | 8928 | 5353 (mDNS) |
| Snapcast | none (it connects out, to 1704 on the server) | 5353 (mDNS), to find the server |

With `--no-mdns`, a Sendspin server can't find the player by itself, and Snapcast needs
`--server`.

## In the setup file

```toml
[receivers.sendspin]
enabled = true
name = "Living room"        # default: Audio Ninja
port = 8928
unpaired_access = false     # only paired servers; left out: any may play

[receivers.snapcast]
enabled = true
name = "Living room"
server = "192.168.1.5"      # left out: look for one on the network
```

The Sendspin player's key is in `sendspin-player-key` next to the setup file. Servers know the
player by it, so keep it when you move the setup to another computer. The pairings and the token are
in `sendspin-player-pairings` beside it, readable by you only.

The API is in the [reference](../api/reference.md#receivers).

Sendspin is a trademark of the Open Home Foundation. Audio Ninja is not affiliated with it, or with
Music Assistant or Snapcast.
