---
title: Play from your phone
---

Pick Audio Ninja in a music app on your phone, like any other speaker on your network, and the music plays on your
whole layout. This works with apps that play to **DLNA** devices, on Android and iPhone. Linux computers can also send
their sound over **AirPlay 1**.

:::caution[Status: tested in simulation only]
DLNA was tested with simulated apps and with the DLNA library that Home Assistant uses. AirPlay was tested with a
simulated sender, and with PulseAudio 16.1 and PipeWire 1.0.5 on a virtual network. Nobody has tried a real phone yet.
:::

For Music Assistant and Snapcast, see [Play from Music Assistant or Snapcast](music-servers.md). To send sound the other
way, from Audio Ninja *to* DLNA and Sonos speakers, see [DLNA and Sonos speakers](../speakers/dlna.md).

## What you need

- The daemon [running](../get-started/quick-start.md), on the same network as the phone
- An app that plays to DLNA or UPnP devices, for example BubbleUPnP on Android. **iPhones, iPads and Macs can't be
  counted on over AirPlay**: see [Which AirPlay senders work](#which-airplay-senders-work)
- A network you trust. While this is on, [any device on it](#who-can-use-it) can play here

## Turn it on

In the app, open **Sources → Phones and apps** and turn on **DLNA / UPnP**. The name that phones show is "Audio Ninja".
To change it, open **Settings → Play from a phone → Name and port**.

Or on the command line:

```bash
audio-ninja receivers enable dlna --name "Living room"
```

Then open the music app on your phone, choose "Living room" as the player, and play something. For AirPlay, turn on
**AirPlay 1**, or `airplay` on the command line, and choose the speaker where your computer lists its sound outputs.

It stays on after a restart, until you turn it off with the same switch or with `audio-ninja receivers disable dlna`.

## Check it worked

The switch in **Sources** says who is playing. On the command line:

```bash
audio-ninja receivers list
```

```text
receiver   name                       port  state
dlna       Living room               49210  playing
airplay    Audio Ninja               49220  off
…

Playing from 192.168.1.9: Song title

When a sender starts while something plays: it takes over (last-wins)
```

## Who can use it

Neither has a password. While one is on, **any device on your local network can play to it**, pause and stop what it
plays, and change the volume. AirPlay sound isn't encrypted on the way either.

- **The rest of Audio Ninja stays closed.** Each has a port of its own, and the app and the API aren't on it. They stay
  behind [the code](../reference/configuration.md#remote-access-and-the-api-token).
- **Only devices with a local address are answered.** A phone that comes in over a VPN may have another kind of
  address, and is then refused. So are web pages.
- **An app can't use it to look into the daemon's computer.** Only `http` and `https` addresses play, and none that lead
  back into that computer.
- **The volume never goes above full** (0 dB).

If the daemon's computer has a firewall, let these in from your local network:

| Receiver | TCP | UDP |
|---|---|---|
| DLNA | 49210 | 1900 |
| AirPlay | 49220 | 49220 to 49222, and 5353 |

## When something is already playing

By default, **the last one to start wins**: a phone that starts to play takes over from a file, the queue, the radio or
another phone. To let what plays go on instead, choose **What plays goes on** in **Settings → Play from a phone**, or:

```bash
audio-ninja receivers policy keep-playing
audio-ninja receivers policy last-wins      # back to the default
```

A new phone is then refused until what plays is paused, stopped or over. The one that plays can still change its own
track.

Anything you play in Audio Ninja itself takes over from the phone either way. A DLNA app shows that it was stopped. An
AirPlay sender isn't told: pause there and play again to take over once more.

## What works with DLNA

- **Play, pause, stop, volume and mute**, in the app or in Audio Ninja. Each shows what the other did. The volume is
  Audio Ninja's own, for everything it plays, and is saved.
- **Formats**: MP3, FLAC, WAV, AAC-LC, Ogg Vorbis and Opus, and Apple Lossless and AAC in `.m4a` files that have their
  [index at the start](formats.md#m4a-and-mp4-from-a-web-address).
- **Jumping to another place in a track**: Audio Ninja fetches the track again up to there, so a jump far into a long
  one takes a moment. Radio can't do it.
- **Covers**: from the address that the app gives, or else the picture in the file. Audio Ninja fetches it only from the
  app's own device, the server that the music comes from, or the internet.

Not there yet: playing one track into the next without a gap (the [queue](queue.md#from-one-song-into-the-next) does),
playlists as a single address, uncompressed `audio/L16`,
and videos or pictures.

## Which AirPlay senders work

Audio Ninja understands AirPlay 1, also called RAOP or AirTunes, and only **without encryption**.

| Sender | Does it work? |
|---|---|
| PipeWire and PulseAudio on Linux, with their module `module-raop-discover` turned on | Yes, on a virtual network |
| Other programs that send unencrypted AirPlay 1 | They should. Nobody has tried |
| iPhone, iPad and Mac | Don't count on it. Nobody has tried |
| Anything that only speaks AirPlay 2 | No. It doesn't show the speaker, and AirPlay 2 isn't planned |

Apple's devices ask an AirPlay 1 speaker to prove that it is licensed, or encrypt the sound for it, with a secret key
that only licensed speakers have. Audio Ninja doesn't have that key and doesn't copy it. They may show the speaker and
then fail to play. `audio-ninja receivers list` says so when a sender gives up for this reason. On an iPhone, use a
music app that plays to DLNA devices.

What works once a sender plays:

- **Pause, skip and seek** from the sender, and its volume and mute.
- **Title, artist, album, cover and length**, if it sends them.
- **Stereo or mono** sound, 16-bit, uncompressed or as Apple Lossless.

Pausing in Audio Ninja doesn't pause the sender: what it sends meanwhile is skipped. The sound of a video on the sender
can be late: outputs that add a delay of their own, such as network speakers and stereo zones, play that much later
than the sender expects.

## If something is wrong

- **The app doesn't list Audio Ninja** → the phone is on another network, such as a guest Wi-Fi, or a firewall is in the
  way → join the same network, and open the ports above.
- **The switch says "Couldn't start"** → another program uses the port → choose another one under **Name and port**.
- **"mDNS is turned off (--no-mdns)"** → AirPlay senders can't find the speaker when the daemon was started with that
  option → start it without.
- **The app says it plays, but nothing is heard** → the track is in a format that doesn't play, or on a server that the
  daemon's computer can't reach → try an MP3 file that is on the phone.

## In the setup file

```toml
[receivers]
policy = "last_wins"        # or "keep_playing"

[receivers.dlna]
enabled = true
name = "Living room"        # default: Audio Ninja
port = 49210
# bind = "192.168.1.20"     # listen on one address instead of all

[receivers.airplay]         # the same settings
enabled = true
port = 49220                # and UDP 49220 to 49222
```

The daemon adds an `identity` to each, by which apps know it again. Leave it as it is.

The API is in the [reference](../api/reference.md#receivers).
