---
title: Android app
---

The same app as on the desktop, on your Android phone or tablet. It controls Audio Ninja on your computer: what plays,
the volume, the room and everything else.

:::caution[Status: tested in simulation only]
Tested on an emulated phone with Android 16. Nobody has reported trying a real phone yet. It is a test build that you
install by hand: it isn't on Google Play or F-Droid.
:::

## What you need

- Android 10 or newer
- A GitHub account, which GitHub asks for when you download a test build
- The daemon, [open to other devices](../get-started/phone-and-other-computers.md#let-other-devices-in), and its code
- The phone in the same Wi-Fi as that computer. Use a network you trust: the code and everything else travel
  unencrypted

## Install it

All on the phone, in its browser:

1. Sign in to [GitHub](https://github.com/login).
2. Open the [nightly test runs](https://github.com/mr-u0b0dy/audio-ninja/actions/workflows/ci.yml?query=event%3Aschedule+is%3Asuccess)
   and press the first one in the list.
3. Scroll down to **Artifacts** and press `audio-ninja-android-test.apk`. A night without a change to Audio Ninja has
   none: go back and take the next run.
4. Open the downloaded file. Android asks once whether this browser may install apps: allow it, go back and press
   **Install**.

Play Protect may say that it doesn't know the app. That is true: the test build is signed with
[a key that anyone can use](https://github.com/mr-u0b0dy/audio-ninja/tree/main/crates/android), so it proves nothing
about who made the file. Install it only from the page above.

A newer test build installs over the older one and keeps your daemons.

## Connect it

1. Open **Audio Ninja** and type the computer's address, such as `192.168.1.20`.
2. Type the code and press **Connect**.

The phone remembers both. The button on top of **Now playing** says which daemon this is. Press it to choose another one
or to add one.

## Check it worked

Change the volume on the phone. The slider in the app on the computer follows.

## What is different from the computer

- **Files you save**, such as a layout or a diagnostics report, go where you tell Android to put them.
- **Files you send** to play are chosen in Android's own file picker. It shows every file, also those that Audio Ninja
  can't play.
- **The phone is only a remote control.** To play music from it, see [Play from your phone](../listen/receivers.md).

Not there yet, and on the [roadmap](../todo/index.md): finding the daemon by itself, scanning its code, controls in the
notifications and on the lock screen, and the phone as [a speaker](../speakers/phone-as-speaker.md) or
[a measuring microphone](../room/phone-microphone.md).

## If something is wrong

- **"Nothing answered at …"** → the phone isn't in the same Wi-Fi, or the daemon listens only to its own computer →
  open the address with `:8080` after it in the phone's browser. If that doesn't work either, start the daemon with
  `--bind 0.0.0.0` and allow TCP port 8080 in the firewall.
- **"Audio Ninja needs a newer Android System WebView"** → Android draws the app with this part, and yours is too old →
  update **Android System WebView** in the Play Store.
- **Android says "App not installed"** → an Audio Ninja with another key is there → remove it first.
- **There is no artifact on GitHub's page** → that night built none, or you aren't signed in → sign in,
  or take another run. They are kept for three months.
