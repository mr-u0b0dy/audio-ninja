---
title: Broadcast with Auracast
---

With Auracast, one computer plays to any number of speakers, earbuds and hearing aids near it at once, without pairing
them. Audio Ninja can broadcast the stereo mix of your room that way, from Linux.

:::caution[Status: experimental, tested in simulation only]
An emulated Bluetooth adapter went on the air, with the name, the code and both sides as they should be. No real adapter
has broadcast yet, and no real speaker or earbuds have played it. It isn't in the downloads: you build it yourself.
:::

## What you need

- **The source code of Audio Ninja**, [0.2.0-rc.2 or newer](../get-started/update.md#which-version-a-page-is-about),
  to [build it yourself](#build-it-in)
- **Linux with PipeWire 1.6 and WirePlumber 0.5 or newer**, such as Ubuntu 26.04. Windows and macOS have no way for
  programs to broadcast
- **A Bluetooth adapter that can broadcast.** Few can, even among those with LE Audio. Intel's BE200 and MediaTek's MT7921
  are reported to work with Linux
- **Speakers or earbuds with Auracast**, and often their maker's app to choose the broadcast
- **LE Audio turned on in Linux**: the first two steps of [Turn it on in Linux](le-audio.md#turn-it-on-in-linux)

Then ask your adapter:

```bash
bluetoothctl mgmt.info
```

It can broadcast if the line **current settings** shows `iso-broadcaster`.

## Build it in

Build Audio Ninja [from its source](../get-started/install.md), and then the daemon once more, in the same folder:

```bash
cargo install --path crates/daemon --features auracast
```

Stop the daemon that runs, and start this one. It has to run as the user who is logged in.

## Go on the air

In the app:

1. Open **Settings** and turn on **Broadcast** under **Auracast broadcast (experimental)**. The computer's own sound stops
   for a moment.
2. Wait for **On the air**.
3. Open **Room** and turn on **Auracast broadcast** under **Stereo zones**.
4. Choose **Audio Ninja** among the broadcasts on your speaker or earbuds, or in their app.

On the command line:

```bash
audio-ninja auracast on
```

It is on the air as long as it is turned on, also while no music plays. It comes back when the daemon starts again.

## Name, code and quality

Under **Name, code and quality**, or with the command:

```bash
audio-ninja auracast on --name "Garden party" --code --quality standard
```

- **Name**: what devices list, 4 to 32 characters.
- **Code**: what listeners have to enter, 4 to 16 characters. `--code` asks you for it. **Without one, anyone near can
  listen**, as far as Bluetooth reaches, also behind a wall. `--no-code` removes it.
- **Quality**: `high` for most speakers and earbuds. `standard` also works with hearing aids.

## What to expect

- It is a [stereo zone](stereo-zones.md), about 0.1 seconds behind the room. All devices that listen play together.
- Nobody tells Audio Ninja who listens, or whether anyone does.
- When you change it or turn it off, and when the daemon stops, Bluetooth may switch off and on, because Linux otherwise
  keeps the old broadcast. Your mouse or headphones are then gone for some seconds.
- Your system's sound settings list two more outputs while it is turned on, one for each side. Leave them alone.

## Turn it off

Turn **Broadcast** off, or run `audio-ninja auracast off`. That also takes away what it changed on the computer: a
file for WirePlumber in `~/.config/wireplumber/wireplumber.conf.d/`. Do this before you go back to a daemon without broadcasts.

## If something is wrong

- **Settings has no Auracast** → this daemon was built without it, or isn't on Linux → `audio-ninja auracast status` says
  which.
- **"No Bluetooth adapter of this computer can broadcast"** → the adapter can't, or LE Audio isn't turned on → see
  [What you need](#what-you-need).
- **It says Starting for long** → a change takes about 15 seconds → wait, and then turn it off and on again.
- **"The sound system has to start again first"** → log out of the computer and in again.
- **On the air, but a device doesn't list it** → choose `standard` quality, and go closer. Some brands only show broadcasts
  of their own devices.
- **Listed, but silent** → turn it on in **Room** under **Stereo zones**, and play something.
