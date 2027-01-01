---
title: Battery levels
---

Audio Ninja shows how full the battery of a speaker is, and warns you before the speaker stops in the middle of a film.

:::caution[Status: tested in simulation only]
Tested with stand-ins for a Bluetooth service and for speakers, and on emulated phones. Nobody has reported trying it
with a real Bluetooth speaker or phone yet.
:::

There is nothing to set up, but it needs a version
[newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about). A speaker whose charge is known shows
a small battery and its percent:

- In **Room**, beside what the speaker plays on, and in its row under **Stereo zones** or **Headphones**
- In **Health**, in the row of its output
- On the plan of the room in **Now playing**, once it is low

`audio-ninja sinks list` shows it too.

| Charge | What the app does |
|---|---|
| 20% or less | The battery turns red and says **charge soon**. **Health** counts the speaker among what needs attention |
| 5% or less | A message on every screen: "Patio will stop soon". Press **OK**, and it stays away until the speaker has been charged |
| On the charger | A bolt on the battery, and no warnings. Most Bluetooth speakers don't report this |

## Which speakers show one

No battery in the app means that the speaker has none or that nothing reports it. Audio Ninja never guesses.

| Speaker | Shows its charge |
|---|---|
| [Android phone](phone-as-speaker.md) as a speaker, also [a spare one](spare-phone.md) | Yes: the phone's own. Not that of a Bluetooth speaker which the phone plays on |
| [Bluetooth](bluetooth.md) speaker on a Linux computer | If it reports its charge to BlueZ, the Bluetooth service of Linux. See [below](#bluetooth-on-linux) |
| Bluetooth speaker on a Windows computer | If Windows shows its charge in **Settings → Bluetooth & devices** |
| Bluetooth speaker on a Mac | If macOS lists it under **System Information → Bluetooth**. Those are mostly Apple's and Beats' own |
| [Another computer](network-speakers.md) or a [Raspberry Pi](raspberry-pi.md) with the speaker program | No. Its protocol has room for it, but the program doesn't send it |
| [Snapcast](snapcast.md), [Sendspin](sendspin.md), [AES67](aes67.md), [Google Cast](google-cast.md), [DLNA and Sonos](dlna.md) | No: they have no standard message for it |
| [LE Audio](le-audio.md) headphones and speakers | As other Bluetooth speakers on the same system |
| [ESP32](esp32.md) boards | Not yet: Audio Ninja doesn't support them yet |

Earbuds have a battery each. The app shows the emptier one, and leaves out the case.

## Bluetooth on Linux

- **Your computer has to ask the speaker.** Many speakers only report their charge over the profile for phone calls,
  which PipeWire and PulseAudio pass on to BlueZ. In older versions, and with some speakers, nothing arrives.
  `bluetoothctl info` shows a line **Battery Percentage** if it does.
- **With PipeWire or PulseAudio**, each speaker has an output and a battery of its own. Also, the output `default`,
  `pipewire` or `pulse` shows the battery of the Bluetooth speaker that Audio Ninja's sound goes to. While nothing
  plays, that is your system's default output.
- **With BlueALSA**, each speaker has an output and a battery of its own.

## How new it is

The daemon asks the system every 30 seconds while the app is open, and every 5 minutes otherwise. A phone says every
change at once. Many Bluetooth speakers report in steps of 10%, so one can go from 10% to silence without another
word.

## If something is wrong

- **A Bluetooth speaker shows no battery** → look whether your system shows one, as in the table above. If it doesn't,
  Audio Ninja can't know it either.
- **Two speakers with the same name show none** (Windows, macOS) → Audio Ninja can't tell which is which → rename one of
  them in your system's Bluetooth settings.
