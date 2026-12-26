# Play from your phone (DLNA)

Music apps that can play to a DLNA/UPnP device can play to Audio Ninja: pick it in the app
like any other speaker, and the music plays on your whole layout. Audio Ninja is then a
**receiver**. DLNA is the first one; AirPlay, Spotify Connect and Snapcast input are planned.

This is the other direction from [DLNA and Sonos speakers](dlna.md), where Audio Ninja sends
sound to those devices.

::: tip Tested in simulation / loopback only
It is tested with simulated apps, and with the DLNA library that Home Assistant uses on a
virtual network. It has not been tried with a real phone yet.
:::

## Turn it on

Receivers are off until you turn them on, in the app under **Sources → Phones and apps** or with:

```bash
audio-ninja receivers enable dlna --name "Living room"
```

Or turn it on in the app, under [**Settings → Play from a phone**](gui-quick-reference.md#settings).

Then open an app that can play to DLNA devices (BubbleUPnP on Android, for example), choose
"Living room" and play something. `audio-ninja receivers list` shows who is sending:

```
receiver   name                       port  state
dlna       Living room               49210  playing

Playing from 192.168.1.9: Song title

When a sender starts while something plays: it takes over (last-wins)
```

Turn it off with `audio-ninja receivers disable dlna`. The setting, the name and the port are
saved, so it comes back on after a restart.

## Who can use it

UPnP has no passwords: while the receiver is on, **any device on your local network can play
to it**, pause and stop what it plays, and change the volume. So turn it on only on a network
you trust.

- It listens on a port of its own (49210). The control API is not on that port: it stays on
  this computer, or behind its token, as you set it up
  (see [Remote access](configuration.md#remote-access-and-the-api-token)).
- Only addresses on a local network (private and link-local ones) are answered, and web pages
  are refused.
- An app cannot use it to read files or services on the daemon's computer: only `http` and
  `https` addresses play, and those that lead back into the computer are refused.
- The volume never goes above full (0 dB).

If you use a firewall on the daemon's computer, allow TCP port 49210 and UDP port 1900 from
your local network.

## When something is already playing

By default the **last sender wins**: a phone that starts playing takes over from a file, the
play queue, the radio or another phone. To keep what is playing instead:

```bash
audio-ninja receivers policy keep-playing
```

An app is then refused until what plays is paused, stopped or over. The sender that is
playing can still change its own track. `last-wins` goes back.

Anything you play on Audio Ninja itself takes over from the phone in both cases, and the app
shows that it stopped.

## What works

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
```

The API is in the [reference](../api/reference.md#receivers).
