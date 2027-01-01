---
title: Android app
---

The same app as on the desktop, on your Android phone or tablet. It controls Audio Ninja on your computer: what plays,
the volume, the room and everything else. The phone can also [play too](../speakers/phone-as-speaker.md), in time with
your speakers.

:::caution[Status: tested in simulation only]
Tested on emulated phones with Android 16 and 17, and on Android 10 without the app's screens. Nobody has reported trying
a real phone yet. You install it by hand: it isn't on Google Play or F-Droid.
:::

## What you need

- Android 10 or newer
- The daemon, [open to other devices](../get-started/phone-and-other-computers.md#let-other-devices-in). Version
  0.2.0-rc.1 has no QR code and isn't found on the Wi-Fi: type its address and code instead. What needs a newer one
  [says so on its page](../get-started/update.md#which-version-a-page-is-about)
- The phone in the same Wi-Fi as that computer. Use a network you trust: the code and everything else travel
  unencrypted

## Install it

On the phone, in its browser:

1. Open the [release page](https://github.com/mr-u0b0dy/audio-ninja/releases) and press `audio-ninja-android.apk` under
   **Assets** of the newest version. If that is still 0.2.0-rc.1, it has no such file: take
   [a test build](#test-builds) instead.
2. Open the downloaded file. Android asks once whether this browser may install apps: allow it, go back and press
   **Install**.

Play Protect may say that it doesn't know the app: it isn't from Google Play.

**To update it**, do the same with the file of the newer version. It keeps your computers. The app doesn't look for a newer
version of itself, but [says when there is one for the computer](../get-started/update.md), and both come out together.

### Test builds

They have what was added since the last release. GitHub asks for an account when you download one.

1. Sign in to [GitHub](https://github.com/login).
2. Open the [nightly test runs](https://github.com/mr-u0b0dy/audio-ninja/actions/workflows/ci.yml?query=event%3Aschedule+is%3Asuccess)
   and press the first one in the list.
3. Scroll down to **Artifacts** and press `audio-ninja-android-test.apk`. A night without a change to Audio Ninja has
   none: go back and take the next run.

A test build is signed with
[a key that anyone can use](https://github.com/mr-u0b0dy/audio-ninja/tree/main/crates/android), so it proves nothing
about who made the file. Install it only from the page above. A newer one installs over the older one.

**From a test build to a release, or back**: they have different keys, so remove the one before you install the other, and
connect to your computer again.

## Connect it

1. On the computer, open the app, go to **Settings → Phones and other computers** and press **Show the code**.
2. On the phone, open **Audio Ninja**. Android 17 asks whether it may find and connect to devices nearby: allow it, or
   the app can't reach the computer.
3. Press **Scan the code**, allow the camera, and hold the phone in front of the QR code.

Without a camera, type the address, such as `192.168.1.20`, and the code. Under **On this Wi-Fi** the app lists the
computers it finds: **Connect** fills in the address.

The phone remembers the computer. Android keeps the code encrypted, and leaves it out of backups. The button on top of
**Now playing** says which daemon this is. Press it to choose another one or to add one.

## Check it worked

Change the volume on the phone. The slider in the app on the computer follows.

## Control it from the lock screen

Open the app while music plays, or start some in it. From then on the notifications and the lock screen show what
plays, with buttons for pause, next and previous. You don't have to unlock the phone or open the app.

Android 17 may write "This phone" on them. The sound comes from your computer all the same.

The buttons of Bluetooth headphones control it only while [the phone plays too](../speakers/phone-as-speaker.md):
Android gives them to the app that plays sound on the phone.

**The volume keys** change the volume of Audio Ninja, not the phone's:

- while the app is in front, also when nothing plays
- anywhere else, the lock screen included, while something plays and the phone itself makes no sound

While the phone is a speaker itself, they change its own volume, as with any music on it.

One press is 2 dB, and the lowest step is silent: the same range as the slider in the app.

**The controls go away** ten minutes after the music stops, or when you swipe the app away from the recent apps. Open
the app to get them back: Android lets no app put them there from the background, so music that someone starts later
doesn't bring them back by itself.

**Battery:** while something plays, the app keeps a connection to your computer. While nothing plays and the screen is
off, it has none.

## What is different from the computer

- **Files you save**, such as a layout or a diagnostics report, go where you tell Android to put them.
- **Files you send** to play are chosen in Android's own file picker. It shows every file, also those that Audio Ninja
  can't play.
- **Music that is on the phone** doesn't play from this app. For that, see [Play from your phone](../listen/receivers.md).

The phone can also be [a speaker of the room](../speakers/phone-as-speaker.md), a spare one [for
good](../speakers/spare-phone.md), and [the microphone for
calibration](../room/phone-microphone.md).

## What it asks for

- **Camera:** only for the QR code. It is on while you scan, and no picture is kept or sent.
- **Nearby devices** (Android 17 and newer): to find and reach the daemon in your home network.
- **Microphone:** only when you [calibrate with the phone](../room/phone-microphone.md), and only while it measures.
- **Notifications** (Android 13 and newer): when you first make the phone a speaker, so that you can stop it from
  there. Android shows the controls for the music without that.
- **Running while the phone sleeps**, and **being shown on top of other apps** (Android 15 and newer): only if you make
  [a spare phone a permanent speaker](../speakers/spare-phone.md), which explains both.

## If something is wrong

- **"The code of … has changed"** → someone made a new code on the computer → scan it again.
- **"This phone isn't on Wi-Fi"** → it uses mobile data, which doesn't lead to your computer → turn Wi-Fi on.
- **"Android keeps Audio Ninja off your home network"** → **Nearby devices** isn't allowed → press **Open Android's
  settings**, then **Permissions**, and allow it.
- **The computer isn't in the list** → some routers keep devices from seeing each other, and guest networks do it on
  purpose → scan the code or type the address. If that fails too, use the main network.
- **"Nothing answered at …"** → the phone isn't in the same Wi-Fi, or the daemon listens only to its own computer →
  open the address with `:8080` after it in the phone's browser. If that doesn't work either,
  [let other devices in](../get-started/phone-and-other-computers.md#let-other-devices-in) and allow TCP port 8080 in the
  firewall.
- **There are no controls on the lock screen** → they come only once the app has been open while something played → open
  it. If they show in the notifications only, look in Android's settings for the lock screen or for sound, where some
  phones can hide them.
- **The volume keys change the phone's own volume** → nothing plays, or the phone itself makes a sound → open the app.
  If the phone is a speaker, that is how it should be.
- **"Audio Ninja needs a newer Android System WebView"** → Android draws the app with this part, and yours is too old →
  update **Android System WebView** in the Play Store.
- **Android says "App not installed"** → an Audio Ninja with another key is there, such as a test build → remove it
  first.
- **There is no artifact on GitHub's page** → that night built none, or you aren't signed in → sign in,
  or take another run. They are kept for three months.
