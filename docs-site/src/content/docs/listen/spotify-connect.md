---
title: Play Spotify
---

Pick Audio Ninja in the Spotify app, and the music plays on your speakers. Spotify's own player for computers,
**Spotify Soloist**, does the Spotify part, and Audio Ninja plays what comes out of it. This page is for Linux.

:::caution[Status: never tried with Spotify]
Only Audio Ninja's half was tested: on Linux with PipeWire 1.0.5 and virtual outputs, with another program in place of
Soloist. Nobody has tried it with Soloist, a Spotify account or real speakers yet. What this page says about Soloist
comes from [Spotify's documentation](https://developer.spotify.com/documentation/soloist).
:::

## What you need

- The daemon [running](../get-started/quick-start.md) on a Linux computer with **PipeWire**, as the user who is logged
  in. With PulseAudio, Soloist can't choose where it plays
- **Spotify Premium**, and a key for Soloist from your own Spotify developer account. You make the key on Spotify's site
  and accept Spotify's terms there
- The phone or computer with the Spotify app on the same network
- A few minutes every three months: **each version of Soloist stops working 90 days after it was built**, so you have to
  [install a newer one](https://developer.spotify.com/personal/documentation/soloist/reference/downloads-and-updates)
  before then

## 1. Give Spotify an output of its own

Soloist needs somewhere to play that isn't your speakers. Make a file with an output called "Spotify":

```bash
mkdir -p ~/.config/pipewire/pipewire.conf.d
cat > ~/.config/pipewire/pipewire.conf.d/spotify-output.conf <<'END'
context.objects = [
    {   factory = adapter
        args = {
            factory.name            = support.null-audio-sink
            node.name               = "spotify"
            node.description        = "Spotify"
            media.class             = Audio/Sink
            audio.position          = [ FL FR ]
            monitor.channel-volumes = true
        }
    }
]
END
```

Log out and in again, or restart the computer. Your sound settings now list "Spotify" as an output. Leave the output
you had as the one for everything else.

## 2. Let Audio Ninja play it

In the app, open **Sources → This computer**, choose **Monitor of Spotify** as the **Input** and click **Play this
input**. Or on the command line:

```bash
audio-ninja transport load-input --device "Monitor of Spotify"
audio-ninja transport play
```

You can try this half without Spotify. Play any sound file to the new output, and it comes from your speakers:

```bash
pw-play --target spotify song.wav
```

## 3. Set up Soloist

Follow Spotify's [Getting started](https://developer.spotify.com/personal/documentation/soloist/tutorials/getting-started)
to download Soloist and give it your key. Keep the key to yourself. Then start it with a name for the Spotify app and
the output from step 1:

```bash
soloist --device-name "Audio Ninja" --audio-device spotify
```

In the Spotify app, open the list of devices, choose "Audio Ninja" and play something.

## Check it worked

`audio-ninja levels` moves while Spotify plays, and so does the room plan in **Now playing**. Press pause in Audio Ninja:
the speakers go quiet at once. If they don't, Soloist is playing to them directly.

## Good to know

- **After a restart of Audio Ninja**, or after you played something else in it, do step 2 again. Until then Spotify
  plays on, but you don't hear it.
- **Two volumes**: the one in the Spotify app, which Soloist starts at 40%, and the one in Audio Ninja.
- **Now playing** shows "Monitor of Spotify", not the song.
- **Stereo**: in a room with more speakers, the music plays
  [on the front pair only](../room/any-mix.md#stereo-in-a-surround-room).
- **Don't use the "Audio Ninja" output** from [Play the computer's sound](computer-sound.md) for this. It is only there
  while Audio Ninja listens to it. When it goes, the system moves the program to your normal output, where it can
  suddenly be much louder, and it doesn't move back.

## On Windows and macOS

This isn't covered. Soloist exists for both, but nobody has run Audio Ninja's half there yet.
[Play the computer's sound](computer-sound.md) says what would be needed.

## If something is wrong

- **No "Spotify" output** → PipeWire hasn't read the file yet → restart the computer.
- **"device not found: Monitor of Spotify"** → the output isn't there, or the daemon runs as another user → check the
  list with `audio-ninja input list`.
- **Audio Ninja says it plays, but `levels` doesn't move** → Soloist plays somewhere else → start it with
  `--audio-device spotify`.
- **"Audio Ninja" isn't in the Spotify app**, or Soloist ends by itself → Spotify's
  [Getting started](https://developer.spotify.com/personal/documentation/soloist/tutorials/getting-started) has a list of
  causes. An exit code of 10 means that this version is too old.

## Why Audio Ninja has no Spotify receiver

The plan was to build one with librespot, an open-source library that Spotify doesn't make or support. Since late 2025
its users [report](https://github.com/librespot-org/librespot/issues/1649) that Spotify refuses to play for some
accounts. According to [a forum post from November 2026](https://community.volumio.com/t/2026-spotify-plugin/77605/30),
Spotify's support said that such players are being phased out, and that only accounts that used one in the last year can
go on. We haven't seen that from Spotify itself. In August 2026 Spotify
[released Soloist](https://developer.spotify.com/blog/2026-08-13-introducing-spotify-soloist), which is the way it offers.
