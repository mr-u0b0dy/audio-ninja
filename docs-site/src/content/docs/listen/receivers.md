---
title: Play from your phone (DLNA and AirPlay)
---

Music apps and computers can play to Audio Ninja like to any other speaker on the network,
and the music plays on your whole layout. Audio Ninja is then a **receiver**. This page is
about the two for phones and computers. For Music Assistant and Snapcast, see
[Play from Music Assistant or Snapcast](music-servers.md). Spotify Connect is planned.

| Receiver | For |
|----------|-----|
| `dlna` | Music apps that play to DLNA/UPnP devices, on Android and iPhone |
| `airplay` | Programs that send unencrypted AirPlay 1, such as PipeWire and PulseAudio on Linux. **iPhones, iPads and Macs may not work**: see [Which AirPlay senders work](#which-airplay-senders-work) |

This is the other direction from [DLNA and Sonos speakers](../speakers/dlna.md), where Audio Ninja sends
sound to those devices.

:::tip[Tested in simulation / loopback only]
DLNA is tested with simulated apps, and with the DLNA library that Home Assistant uses on a
virtual network. AirPlay is tested with a simulated sender, and with PulseAudio 16.1 and
PipeWire 1.0.5 on a virtual network. Neither has been tried with a real phone yet.
:::

## Turn it on

Receivers are off until you turn them on, in the app under **Sources → Phones and apps** or with:

```bash
audio-ninja receivers enable dlna --name "Living room"
```

Or turn it on in the app, under [**Settings → Play from a phone**](../get-started/the-app.md#settings).

Then open an app that can play to DLNA devices (BubbleUPnP on Android, for example), choose
"Living room" and play something. For AirPlay, turn on `airplay` the same way, and choose the
speaker where your computer lists its sound outputs. `audio-ninja receivers list` shows who is
sending:

```text
receiver   name                       port  state
dlna       Living room               49210  playing
airplay    Audio Ninja               49220  off

Playing from 192.168.1.9: Song title

When a sender starts while something plays: it takes over (last-wins)
```

Turn it off with `audio-ninja receivers disable dlna` (or `airplay`). The setting, the name and the port are
saved, so it comes back on after a restart.

## Who can use it

Neither receiver has a password: while one is on, **any device on your local network can play
to it**, pause and stop what it plays, and change the volume. So turn it on only on a network
you trust. AirPlay audio is not encrypted on the way either.

- Each listens on ports of its own (49210 for DLNA, 49220 for AirPlay). The control API is not
  on those ports: it stays on this computer, or behind its token, as you set it up
  (see [Remote access](../reference/configuration.md#remote-access-and-the-api-token)).
- Only addresses on a local network (private and link-local ones) are answered, and web pages
  are refused.
- An app cannot use DLNA to read files or services on the daemon's computer: only `http` and
  `https` addresses play, and those that lead back into the computer are refused. AirPlay
  fetches nothing.
- The volume never goes above full (0 dB).

If you use a firewall on the daemon's computer, allow these from your local network:

| Receiver | TCP | UDP |
|----------|-----|-----|
| DLNA | 49210 | 1900 |
| AirPlay | 49220 | 49220 to 49222, and 5353 (mDNS) |

## When something is already playing

By default the **last sender wins**: a phone that starts playing takes over from a file, the
play queue, the radio or another phone. To keep what is playing instead:

```bash
audio-ninja receivers policy keep-playing
```

An app is then refused until what plays is paused, stopped or over. The sender that is
playing can still change its own track. `last-wins` goes back.

Anything you play on Audio Ninja itself takes over from the phone in both cases. A DLNA app
shows that it stopped. An AirPlay sender is not told: pause and play it there to take over
again.

## What works with DLNA

- **Play, pause, stop, volume and mute**, from the app or from Audio Ninja; each shows what
  the other did.
- **Formats**: MP3, FLAC, WAV, AAC-LC, Ogg Vorbis and Opus, the ones that
  [play as streams](streams-and-queue.md). ALAC and AAC in `.m4a` files play only when the
  file's index is at its start.
- **Seek**: Audio Ninja fetches the track again and skips to the place, so a jump far into a
  long track takes a moment. Radio stations can't seek.
- **The volume is Audio Ninja's own volume**, for everything it plays. It is saved.

Not there yet: gapless playback (`SetNextAVTransportURI`), raw `audio/L16`, playlists as a
single address, and videos or pictures.

**Covers**: when the app says where the cover is, Audio Ninja fetches it from the app's own device,
from the server the music comes from, or from the internet. It asks no other device on your network
for one. Without an address, the cover in the file itself is shown, if it has one.

## Which AirPlay senders work

The receiver speaks AirPlay 1 (also called RAOP or AirTunes), **unencrypted**. It is written
from public descriptions of the protocol.

- **Work** (tried on a virtual network): **PipeWire** and **PulseAudio** on Linux, with their
  AirPlay discovery module (`module-raop-discover`) turned on. Other programs that send
  unencrypted AirPlay 1 should work too, but have not been tried.
- **iPhone, iPad and Mac: don't count on it.** Apple's devices ask an AirPlay 1 speaker to
  prove that it is licensed, or encrypt the audio for it, with a secret key that Apple puts in
  licensed speakers. Audio Ninja does not have that key and does not copy it. They may show the
  speaker and then fail to play. This has not been tried with real devices. When a sender gives
  up for this reason, `audio-ninja receivers list` says so.
- **Not possible**: senders and apps that only use AirPlay 2. They don't show the speaker at
  all. AirPlay 2 is not planned.

From an iPhone, a music app that plays to DLNA devices is the way that needs no key.

What works once a sender plays: pause, skip and seek from the sender, its volume and mute, and
title, artist, album, cover and length when it sends them. Lost packets are asked for again. The
volume is Audio Ninja's own, as with DLNA.

- Pausing on Audio Ninja does not pause the sender: what it sends meanwhile is skipped.
- The sender plays about 1.5 to 2 seconds ahead and says when each sound is to be heard. Audio
  Ninja keeps to that for a sound card on the daemon's computer. Outputs that add a delay of
  their own (network speakers, stereo zones) are heard that much later, so the picture of a
  video on the sender can be early.
- Stereo or mono, 16-bit PCM or Apple Lossless.

## In the setup file

```toml
[receivers]
policy = "last_wins"        # or "keep_playing"

[receivers.dlna]
enabled = true
name = "Living room"        # default: Audio Ninja
port = 49210
identity = "119da4f2-d32d-46d7-b87a-1654e88e3f2d"   # made once; apps know it by this
# bind = "192.168.1.20"     # listen on one address instead of all

[receivers.airplay]         # the same settings
enabled = true
port = 49220                # audio, control and timing use UDP 49220 to 49222
```

With `--no-mdns`, AirPlay senders can't find the receiver by themselves.

The API is in the [reference](../api/reference.md#receivers).
