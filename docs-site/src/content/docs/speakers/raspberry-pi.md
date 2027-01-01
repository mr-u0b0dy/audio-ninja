---
title: Raspberry Pi image
---

A ready-made memory card for a Raspberry Pi: write one file to it, and the Pi starts as an Audio Ninja speaker. A second
file makes it the computer that runs Audio Ninja itself.

:::caution[Status: tested on an emulated Pi only]
Each image was started on an emulated Raspberry Pi 3 with a simulated Wi-Fi and a sound card that plays to nowhere:
setting it up from a phone and from the file, joining the Wi-Fi, being found by the daemon, and the app with its code.
Nobody has reported trying a real Raspberry Pi, a sound board or a real Wi-Fi yet.
:::

## What you need

- A Raspberry Pi 3B, 3B+, 4, 5 or Zero 2 W, and its power supply
- A memory card with 8 GB or more. Everything on it is erased
- Something to play on: a sound board (a DAC or an amplifier that sits on the Pi), a USB sound card, or the
  headphone socket of a 3 or 4
- The [daemon](../get-started/install.md) on another computer, with
  [the two ports for network speakers](network-speakers.md#start-the-daemon). Not if this Pi is to run it
- A network you trust, as with [every network speaker](network-speakers.md#what-you-need)

## Get the image

| The Pi is | File |
|---|---|
| A speaker of the room | `audio-ninja-speaker-for-raspberry-pi.img.xz` |
| The computer with the daemon and the app | `audio-ninja-for-raspberry-pi.img.xz` |

They are on the [releases page](https://github.com/mr-u0b0dy/audio-ninja/releases), under **Assets** of the newest
version. They come about an hour after its other files.

**If that is still 0.2.0-rc.1**, it has no such files: look for a test build instead. GitHub asks for an account when you
download one:

1. Sign in to [GitHub](https://github.com/login).
2. Open the [test
   builds](https://github.com/mr-u0b0dy/audio-ninja/actions/workflows/raspberry-pi.yml?query=is%3Asuccess) and press
   the first one in the list.
3. Scroll down to **Artifacts**, take `raspberry-pi-speaker` or `raspberry-pi-daemon`, and unpack the file. They are
   kept for a week, and not every run has them. If you find none, install Raspberry Pi OS Lite, and on it
   [the speaker program](network-speakers.md#put-the-program-on-the-speakers-computer) or
   [the daemon](../get-started/install.md#download-it).

## Write it to the card

Open [Raspberry Pi Imager](https://www.raspberrypi.com/software/), choose your Pi, then **Use custom** and the `.img.xz`
file, and then the card. If it offers to change settings, choose no: this image doesn't read them.

## Set it up

There are two ways. Both keep the Wi-Fi password only in the part of the card that the system uses. Whoever has the card
in their hands can still find it there, as on any computer without a login.

### In a file on the card

1. Take the card out of the computer and put it back in. A drive called `bootfs` shows up.
2. Open `audio-ninja.toml` on it with a text editor. Fill in your Wi-Fi and its password, your country, the name, and
   your sound board if you have one. The file explains each line and lists the boards.
3. Save it, put the card into the Pi and plug it in. The first start takes a few minutes.

The Pi takes the Wi-Fi password out of that file as soon as it has saved it.

### With your phone

This needs a screen on the Pi, or a second look at the card, because only those tell you the password of the setup
Wi-Fi.

1. Put the card into the Pi and plug it in, without a network cable. After a few minutes it opens a Wi-Fi called
   **Audio Ninja setup** and four letters or digits.
2. Its password is on the screen, with a QR code to join. Without a screen, unplug the Pi, put the card into your
   computer and open `audio-ninja-status.txt`. The password stays the same.
3. Join that Wi-Fi with your phone. The setup page opens, or type `10.42.0.1` in the browser.
4. Fill it in and press **Save and restart**.

Each Pi makes up its own password. The setup Wi-Fi closes after 30 minutes and for good once the Pi has been on your
network. To open it again, unplug the Pi and plug it in, or empty `wifi_name` in the file.

## Use the speaker

It looks for the daemon by itself. In the app, open **Room** and give it a place, as in
[Assign speakers](network-speakers.md#assign-speakers).

It plays on the sound board first, then on a USB sound card, then on the headphone socket, then on HDMI. More options,
such as a [headphone mix](network-speakers.md#headphones-and-stereo-mixes), go into `/etc/default/audio-ninja-speaker`
on the Pi.

## Use the daemon

1. Open `http://audio-ninja.local:8080` in a browser on a device in your network. If that name isn't found, use the
   address in `audio-ninja-status.txt`.
2. It asks for a code. A screen on the Pi shows it, with a QR code for the [Android app](../android/index.md), and the
   setup page shows it at the end.

Without a screen, write `show_code = true` in `audio-ninja.toml`. After the next start the code is in
`audio-ninja-status.txt`. Change it back when you have it: anybody with the card can read that file.

Network speakers can connect right away. The daemon keeps its setup and the music that you
[send to it](../listen/send-files.md) on the card.

## Check it worked

- **The speaker**: it is in the app under **Room**, with the name you gave it.
- **The daemon**: the app opens and lists an output.
- **On the card**: `audio-ninja-status.txt` says how the last start went, with the address on your network.

## Change something later

Unplug the Pi, change `audio-ninja.toml` on your computer, and start the Pi again. An empty `wifi_password` keeps the
saved one.

**Power cuts**: with `read_only = true`, the speaker only reads its card, so pulling the plug can't damage it. That
starts after it has been on your network once. The daemon image doesn't have it, because it has to save what you set
up.

**SSH** is off. With your public key as `ssh_key` you can log in as `pi`, for example with `ssh pi@audio-ninja.local`.
There is no password, for anybody.

## Keep it up to date

- **The system**: security updates of Debian install themselves, except with `read_only`. Those of Raspberry Pi, the
  kernel among them, don't: with SSH, run `sudo apt update` and `sudo apt full-upgrade`.
- **Audio Ninja** doesn't update itself. The app says when there is a newer version for the daemon. With SSH, download
  the `_arm64.deb` file of `audio-ninja` or `audio-ninja-speaker` from the [releases
  page](https://github.com/mr-u0b0dy/audio-ninja/releases) to the Pi, and install it:

  ```bash
  sudo apt install ./audio-ninja*_arm64.deb
  ```

- **Without SSH**, write the newer image to the card and set it up again. Keep a copy of `audio-ninja.toml`. For the
  daemon, [save your layout](../room/saved-layouts.md) first, because the card is erased.

## If something is wrong

- **Nothing shows up** → open `audio-ninja-status.txt` on the card → lines that start with `!` say what is wrong in
  `audio-ninja.toml`.
- **There is no `audio-ninja-status.txt`** → the Pi never got to a network or to the setup Wi-Fi → give it five
  minutes, or use a network cable.
- **The setup Wi-Fi opens although the file has your Wi-Fi** → the Pi couldn't join it, most often because of the
  password → fill in the setup page.
- **The app doesn't find the speaker** → see [network speakers](network-speakers.md#if-something-is-wrong).
- **The speaker is there but silent** → the wrong sound board is chosen → the file lists what the kernel supports. Some
  boards work with the settings of another one: ask whoever made yours for the name of its "overlay".
- **`audio-ninja.local` isn't found** → your device doesn't look for such names → use the address.

## What is inside

[Raspberry Pi OS Lite](https://www.raspberrypi.com/software/operating-systems/), 64-bit, with the Audio Ninja package
and a small setup program. Taken out are cloud-init, Raspberry Pi Connect, the compilers, and drivers for Wi-Fi
adapters that few people have. The source code of everything is in the file `audio-ninja-raspberry-pi-sources.tar`
next to the images: see [Legal](../legal.md#the-images-for-raspberry-pi). You can [build the images
yourself](../developers/releasing.md#the-raspberry-pi-images).

Raspberry Pi is a trademark of Raspberry Pi Ltd. The images aren't made or endorsed by Raspberry Pi Ltd.
