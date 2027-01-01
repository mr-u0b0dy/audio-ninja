---
title: Your phone as a speaker
---

The [Android app](../android/index.md) can play sound too, in time with your other speakers. Use the phone for one of
these:

- **Headphones**: the whole room on your own headphones, every speaker from its own direction
- **One speaker of the room**: for a phone that is connected to a loudspeaker
- **Stereo**: a mix of everything, to take to another room

:::caution[Status: tested in simulation only]
Tested on emulated phones with Android 10, 16 and 17, whose sound goes nowhere. Nobody has reported trying a real phone
or real headphones, so how closely one keeps in time isn't known.
:::

## What you need

- The app on your phone, [connected to your computer](../android/index.md#connect-it). 0.2.0-rc.1
  can't do this yet. If the release page has nothing newer, take [a test build](../android/index.md#test-builds) and
  [build the daemon](../get-started/install.md#build-it)
- Speakers in the Room view, from [a preset](../room/preset-layouts.mdx) or your own
- A firewall on the computer that lets in UDP ports 4850 and 4851
- A network you trust. Anyone on it can connect a speaker and listen: the sound has no password and no encryption

## Let the daemon take speakers

This is off until you turn it on, once, on the computer. If the daemon runs in the background, write this line in its
file `daemon.env`:

```bash
DAEMON_OPTIONS='--speaker-port 4850 --timesync-port 4851'
```

| System | The file | Then |
|---|---|---|
| Linux | `~/.config/audio-ninja/daemon.env` | `systemctl --user restart audio-ninja-daemon` |
| Windows | `%APPDATA%\audio-ninja\daemon.env` | Sign out and in |
| macOS | `~/Library/Application Support/audio-ninja/daemon.env` | [Restart it](../get-started/background-service.md#on-macos) |

If you start it in a terminal, add the two options there.

## Play on the phone

1. In the app on the phone, open **Room** and find **This phone**.
2. Choose what it plays, and press **Play on this phone**. Android asks once whether the app may show notifications.
3. Play something.

You can leave the app then, or turn off the screen. The notification **Playing as headphones** stays, and has a button
to stop.

## Check it worked

Under **This phone** it says "In time with the room." On every device, the app lists the phone under **Room**, as it does
other [network speakers](network-speakers.md#headphones-and-stereo-mixes).

## While it plays

- **The volume keys** change the phone's own volume, not the room's. The slider in the app is for everything.
- **The buttons of headphones**, and those on the lock screen, are for the whole room: pause stops the music
  everywhere.
- **During a call** the phone is silent. It joins in again afterwards.
- **Bluetooth headphones** are late by nature, so the phone gets their sound earlier. How much earlier is a guess
  if Android doesn't know their delay: 0.2 seconds. If you hear the phone after the room, press more under
  **Bluetooth delay**, and less if you hear it before.
- **Battery**: this takes much more than the remote control does, because the phone and its Wi-Fi stay awake. Put it on
  a charger for a long evening. The app shows [how full it is](battery.md) in the room, on your other devices too, and
  warns when it gets low.

## What stops it

- **Stop** in the notification, or **Stop playing here** in the app
- Unplugging the headphones, so that the phone doesn't get loud
- Another app that starts to play
- Ten minutes without sound
- Swiping the app away from the recent apps, or choosing another daemon in it

The room plays on. To start again, open the app: Android lets no app start this from the background.

A phone that nobody uses otherwise can [stay a speaker](spare-phone.md) instead. None of that stops it then.

## If something is wrong

- **"That needs a newer Audio Ninja on the computer"** → the daemon is older than the app → update it.
- **It asks you to start the daemon with two options** → the daemon doesn't have them →
  [write them down](#let-the-daemon-take-speakers) and restart it.
- **"Waiting for the computer" doesn't go away** → a firewall blocks the sound → let in UDP ports 4850 and 4851.
- **It stutters, or has gaps** → the Wi-Fi is slow or busy, or saves energy with the screen off → go nearer to the
  router, use its 5 GHz network, or leave the screen on. From Android 14 on, the app can keep the Wi-Fi quick only while
  the screen is on.
- **It stops after a while with the screen off** → some makers end apps to save the battery → in Android's settings for
  the app, set the battery to **Unrestricted**.
- **Two phones or a phone and a speaker sound like an echo** → one of them is late → for Bluetooth, change the delay as
  above. Without Bluetooth, please [report it](https://github.com/mr-u0b0dy/audio-ninja/issues) with the name of the
  phone.
