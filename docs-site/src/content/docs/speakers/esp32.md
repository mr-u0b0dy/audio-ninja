---
title: ESP32 speaker
---

A small ESP32 board with an amplifier or a DAC becomes an Audio Ninja speaker. You write one file to the board from your
browser, and set it up with your phone.

:::caution[Status: experimental, tested on emulated boards only]
The firmware was started on Espressif's emulator of both chips: setting it up over its page, finding the daemon, and
playing both formats in time by its own account. The emulator has no Wi-Fi, no amplifier and not the speed of a real
chip. Nobody has reported trying a real board yet, so expect surprises, and please [say what
happened](https://github.com/mr-u0b0dy/audio-ninja/issues).
:::

## What you need

- **Audio Ninja** [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about)
- **A board** with 4 MB of flash memory or more, and a USB cable that carries data:

  | Board | Chip | File |
  |---|---|---|
  | ESP32-S3-DevKitC-1, or another board with an **ESP32-S3**. Take this one if you still have to buy: it has more room | ESP32-S3 | `audio-ninja-speaker-esp32s3.bin` |
  | ESP32-DevKitC, "ESP32 DevKit V1", or another board with the **first ESP32** | ESP32 | `audio-ninja-speaker-esp32.bin` |

  The ESP32-C3, C6, S2 and others don't work with these files.
- **Something that makes sound of it**, with an I2S input:

  | Part | For |
  |---|---|
  | **MAX98357A** | A loudspeaker without an amplifier of its own, of 4 ohms or more. About 3 watts |
  | **PCM5102A** | An amplifier or active speaker with a line input |

- **A USB power supply** with 5 volts and 2 amperes, for an amplifier that is to play loud
- **Wi-Fi with 2.4 GHz**. These boards can't use 5 GHz
- The [daemon](../get-started/install.md) on a computer, with
  [the two ports for network speakers](network-speakers.md#start-the-daemon)
- A network you trust, as with [every network speaker](network-speakers.md#what-you-need)

## 1. Wire it

Unplug the board first. These are the pins that the firmware uses unless you tell it others.

**MAX98357A**, with the loudspeaker on its two outputs and nowhere else:

| MAX98357A | ESP32-S3 | ESP32 |
|---|---|---|
| VIN | 5V | 5V or VIN |
| GND | GND | GND |
| BCLK | GPIO 5 | GPIO 26 |
| LRC | GPIO 6 | GPIO 25 |
| DIN | GPIO 7 | GPIO 22 |
| GAIN, SD | Leave open | Leave open |

**PCM5102A**:

| PCM5102A | ESP32-S3 | ESP32 |
|---|---|---|
| VIN | 5V | 5V or VIN |
| GND | GND | GND |
| SCK | GND | GND |
| BCK | GPIO 5 | GPIO 26 |
| LCK, or LRCK | GPIO 6 | GPIO 25 |
| DIN | GPIO 7 | GPIO 22 |

SCK has to go to GND, because the board sends no clock for it. On some PCM5102A modules you also have to close small
solder bridges, or the module stays mute: see what its seller says about **XSMT**.

Either part has the same sound on both sides when the board is one speaker of the room.

## 2. Get the file

Download the file for your chip from the [releases page](https://github.com/mr-u0b0dy/audio-ninja/releases), under
**Assets** of the newest version.

**If that is 0.2.0-rc.2 or older**, it has no such file: look for a test build instead. GitHub asks for an account when
you download one.

1. Sign in to [GitHub](https://github.com/login).
2. Open the [test
   builds](https://github.com/mr-u0b0dy/audio-ninja/actions/workflows/esp32.yml?query=is%3Asuccess) and press the first
   one in the list.
3. Scroll down to **Artifacts**, take `packages-esp32s3` or `packages-esp32`, and unpack the file. They are kept for a
   week. If you find none, [build it yourself](#build-it-yourself).

## 3. Write it to the board

### In the browser

This needs Chrome or Edge on a computer.

1. Plug the board in. If it has two USB ports, take the one marked **UART** or **COM**.
2. Open [Espressif's ESP Tool](https://espressif.github.io/esptool-js/) and press **Connect**. Choose the board from the
   list: often its name has **USB**, **CP210** or **CH340** in it.
3. Write `0x0` under **Flash Address**, choose the file, and press **Program**.
4. Wait until the bar is full and the button for the file is back, and press **Disconnect**.

If it can't connect, hold **BOOT** on the board, press **RST** or **EN** once, let **BOOT** go, and try again.

### With espflash

[espflash](https://github.com/esp-rs/espflash) does the same in a terminal:

```bash
espflash write-bin 0x0 audio-ninja-speaker-esp32s3.bin
```

## 4. Set it up

Each board makes up its own password for the setup Wi-Fi, and says it over the USB cable.

1. In ESP Tool, press **Start** under **Console**, then **Reset**. With espflash, run `espflash monitor`. After a few
   seconds it says:

   ```text
   To set up this speaker, join this Wi-Fi with your phone:
     Wi-Fi:    Audio Ninja setup 3f1a
     Password: vzwpe2bxs8
     Then open http://192.168.4.1
   ```

2. Join that Wi-Fi with your phone. The setup page opens, or type `192.168.4.1` in the browser.
3. Choose your Wi-Fi, give its password, and give the speaker a name, such as "Living room left".
4. Choose what it plays: one speaker of the room, or a [stereo mix](stereo-zones.md) of all of it.
5. If you wired it to other pins, open **Wiring and address** and write them there.
6. Press **Save and restart**. The setup Wi-Fi closes.

From then on the board needs only power. It looks for the daemon by itself.

## 5. Give it a place

In the app, open **Room** and choose the speaker for a place, as in
[Assign speakers](network-speakers.md#assign-speakers). One with a stereo mix needs no place.

## Check it worked

- **In the app**: the speaker is under **Room** with the name you gave it, and the test tone of its place comes from it.
- **Over the cable**: while it plays, it says every 10 seconds how it is doing. `timing` is how far it is from the moment
  the sound should be heard, by its own account:

  ```text
  clock in step (round trip 0.7 ms); playing, timing +0.20 ms, …; 3230 packets, 0 late, 0 frames lost, …
  ```

To check it with a microphone, [measure it](measure-sync.md).

## Change something later

Hold **BOOT** for 3 seconds while the speaker runs. The setup Wi-Fi opens again, with the same password as before. An
empty password field keeps the one it has.

**A newer version**: write the newer file to the board in the same way. It keeps its settings, as long as you don't
choose to erase the board. It doesn't update itself.

## If something is wrong

- **The browser lists no board** → the cable only charges, or your system lacks the driver of the board's USB chip → try
  another cable, then look up "CP2102" or "CH340" with the name of your system.
- **The setup Wi-Fi opens again after you saved** → the board couldn't join your Wi-Fi → the page says so: check the
  password, and that the Wi-Fi has 2.4 GHz. Left alone, the board tries again after 5 minutes.
- **The app doesn't find it** → see [network speakers](network-speakers.md#if-something-is-wrong). Some Wi-Fi routers
  keep devices apart: write the computer's address, such as `192.168.1.20`, under **Wiring and address**.
- **It is there but silent** → a wire is on another pin, or a PCM5102A is mute → compare the tables above.
- **Loud noise or crackling** → BCLK and LRC are swapped, a wire is loose, or the power supply is too weak.
- **Short gaps** → `frames lost` counts up if the Wi-Fi loses packets, and `buffers late` if the board can't keep up →
  move it closer to the router, or [send it Opus](network-speakers.md#save-bandwidth-opus). For late buffers, go back from
  Opus to PCM.

## What it can't do yet

- Play the [headphone mix](network-speakers.md#headphones-and-stereo-mixes)
- Show a [battery](battery.md)
- Update itself over the network. That would need a signed file, so that nobody else on the network can change what the
  board runs
- Keep your Wi-Fi password from somebody who has the board in their hands: it is in its memory as it is

## Build it yourself

On Linux, in the [source code](../developers/index.md). The first time takes a while, because it downloads Espressif's
tools.

```bash
cargo install --locked espup@0.19.0 ldproxy@0.3.5 espflash@4.7.0
espup install --std --targets esp32,esp32s3 --toolchain-version 1.98.1.0
. ~/export-esp.sh
firmware/esp32-speaker/build.sh esp32s3
```

It ends with the name of the file to write. What the board says and when it plays is in `crates/board-speaker`, with
tests that run on your computer. `firmware/esp32-speaker/test/emulate.py` starts the whole firmware on an emulated board.
