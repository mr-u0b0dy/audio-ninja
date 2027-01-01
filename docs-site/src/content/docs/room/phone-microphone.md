---
title: Calibrate with your phone
---

An Android phone can be the microphone for [calibration](calibration.md), so you don't need one on the computer. The
[Android app](../android/index.md) listens with it while the speakers play their tones.

:::caution[Status: tested in simulation only]
Tested with calculated rooms, and on emulated phones with Android 10, 16 and 17, which hear nothing. Nobody has reported
trying a real phone in a real room yet, or compared one with a measurement microphone.
:::

![Calibrate in the Android app: This phone is chosen to listen with, and a text says where to put it.](../../../../../crates/gui/ui/e2e/screenshots/phone-microphone.png)

## What you need

- The app on your phone, [connected to your computer](../android/index.md#connect-it). Both have to be
  [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about): until there is such a version, take
  [a test build](../android/index.md#test-builds) and [build the daemon](../get-started/install.md#build-it)
- Something at your seat to put the phone on, at ear height: a stand, a stack of books, the back of the sofa
- The rest is the same as for [any calibration](calibration.md#what-you-need): a layout, a quiet room and a minute or
  two

## Measure

1. Open the app on the phone, and in it **More → Calibrate**. **This phone** is already chosen.
2. Turn on *Do not disturb*, and pause the music.
3. Press **Start measuring**. The first time, Android asks whether the app may record: allow it while you use the app.
4. You have ten seconds to put the phone at your seat and step back. Most phones have the microphone at the lower edge,
   so keep that free and off the cushions.
5. Keep quiet, and leave the app open. The screen stays on.
6. Look at the result and press **Apply**, as with [any other microphone](calibration.md#in-the-app).

## Check it worked

The result lists every speaker with a delay and a level. If it also says that the phone doesn't tell how its microphone
hears, the next part says what that means.

## What a phone measures well

| | With a phone |
|---|---|
| **Delay** | As well as any microphone |
| **Level** of the speakers beside each other | As well as any microphone, if the phone leaves the sound as it is. Android asks that of phones for such recordings, and the result says if yours doesn't promise it |
| **EQ** of the bass peaks | Roughly. Phones hear less and less below about 100 Hz, so a deep peak can stay |
| **Level of a subwoofer** | Check it by ear. The phone hears it too quietly, so it can come out too loud |

Some makers store in the phone how its microphone hears each frequency. Audio Ninja then takes that out of the
measurement, and the last two get better. If yours doesn't say, the result does.

For the best EQ, use a [measurement microphone](calibration.md#what-you-need) on the computer.

## Find out where your speakers stand

This works with the phone too: go on with [Measure where speakers stand](measured-positions.md) in the app on the same
phone. Measure to and from its lower edge, and turn the phone the same way at each place. 50 cm is not much, so a phone
that lies the other way round spoils the directions.

[Staying audible over room noise](../sound/room-noise.md) can't use the phone.

## What it does with the microphone

It records only from the moment the measurement begins until it ends, and only while the app is open in front of you.
The recording goes to your computer, over the same connection as everything else in the app, and is thrown away after
the measurement. Nothing is stored on the phone.

## Why a browser can't do it

Browsers open the microphone only on encrypted pages, and the daemon has none. Without an Android phone, plug a
microphone into the computer.

## If something is wrong

- **"Android doesn't let Audio Ninja use the microphone"** → press **Open Android's settings**, then **Permissions**, and
  allow the microphone.
- **"The phone has stopped listening"** or **"The app has to stay open"** → someone left the app, or the Wi-Fi was gone
  for more than ten seconds → measure again, and leave the phone alone.
- **"Android gives the phone's microphone to another app, or has it switched off"** → end calls and recordings, and look
  in Android's quick settings for a switch for the microphone.
- **"The phone lost a part of the recording"** → the phone was too busy → close other apps.
- **"The phone can't record at … Hz"** → the outputs play at a rate that the phone doesn't have → set the computer's
  output to 48 kHz.
- **"That needs a newer Audio Ninja on the computer"** → [update it](../get-started/update.md).
- **Something else** → [calibration's own list](calibration.md#if-something-is-wrong) has the rest.
