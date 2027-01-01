---
title: LE Audio speakers and headphones
---

LE Audio is the newer kind of Bluetooth sound, with a shorter delay than classic Bluetooth. Headphones and speakers that
your computer plays to over LE Audio work in Audio Ninja like any [Bluetooth speaker](bluetooth.md): as a stereo zone, or
as one speaker of your layout if you choose that.

:::caution[Status: tested in simulation only]
On Linux, music was sent to an emulated LE Audio device through the real Bluetooth service and PipeWire. How it sounds
there and how late it really is could not be checked. Windows was tested with lists of devices only. Nobody has reported
trying real headphones yet.
:::

## What your system can do

| System | LE Audio | In Audio Ninja | Tried on real devices |
|---|---|---|---|
| Linux with PipeWire 1.6 or newer | Yes, but [you have to turn it on](#turn-it-on-in-linux) | Recognised | Not yet |
| Linux with PulseAudio or BlueALSA | No | | |
| Windows 11, version 22H2 or newer | Only if the computer's maker supplies the drivers for it | Recognised | Not yet |
| Windows 10 | No | | |
| macOS | No: a Mac uses classic Bluetooth with the same headphones | As a classic Bluetooth speaker | Not yet |

This was so on January 1, 2027. [Android phones](phone-as-speaker.md) play to their own LE Audio headphones, and Audio
Ninja only sees the phone.

## What you need

- Audio Ninja [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about). An older one
  takes them for classic Bluetooth
- Headphones or a speaker with **LE Audio**. "Bluetooth 5.3" on the box isn't enough. Many need a switch in their maker's
  app first
- A computer whose Bluetooth can do it. Bluetooth 5.2 or newer is needed, and many such adapters can't

To find out about your computer:

- **Windows**: open **Settings → Bluetooth & devices → Devices**. If **Use LE Audio when available** is there, it can.
- **Linux**: run `bluetoothctl mgmt.info`. The line **current settings** has to show `cis-central`. If only
  **supported settings** shows it, turn it on as described below.

## Turn it on in Linux

Use a distribution from 2026 or later, such as Ubuntu 26.04. Older ones have parts of this, but less of it works.

1. Open `/etc/bluetooth/main.conf` as root, and set these two lines under `[General]`:

   ```ini
   Experimental = true
   KernelExperimental = 6fbaf188-05e0-496a-9885-d6ddfdb4e03e
   ```

2. Restart Bluetooth: `sudo systemctl restart bluetooth`. Everything on Bluetooth disconnects for a moment.
3. Remove the headphones from your Bluetooth settings, and pair them again.
4. Choose the LE Audio profile, often called **BAP**, for the headphones in your sound settings if they still use A2DP.

## Play to them

1. Connect them in your system's Bluetooth settings.
2. Look for them:

   ```bash
   audio-ninja sinks list
   ```

   LE Audio devices have the kind `bluetooth LE Audio (Stereo zone)`.
3. In the app, open **Room** and turn them on under **Stereo zones**. They say **LE Audio** there.

To use one as a speaker of your layout, see [As one speaker](bluetooth.md#as-one-speaker). Everything else then waits for
it, usually for a shorter time than with classic Bluetooth.

Two earbuds, or two speakers sold as a pair, are one output: left plays left, and right plays right.

## The delay

Audio Ninja believes what the system reports if it is 50 ms or more, and assumes 100 ms otherwise. To change it, use
**Bluetooth delay** in the app, or `--latency` as for [any Bluetooth speaker](bluetooth.md#set-the-delay).

## If something is wrong

- **The kind is only `bluetooth`** → the system uses classic Bluetooth for them → check the steps above. They play all the
  same.
- **They aren't in the list on Linux** → the daemon can't reach PipeWire → it has to run as the user who is logged in, not
  as a [system service](../get-started/background-service.md).
- **The sound stutters** → the radio link is too weak → move closer to the computer.

## Broadcasts

To play to many devices at once without pairing them, see [Auracast](auracast.md).
