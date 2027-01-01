---
title: A spare phone as a permanent speaker
---

An Android phone or tablet that nobody uses can stay a speaker. It starts by itself when the phone does, plays with the
screen off, and comes back when the Wi-Fi or your computer was away.

For the phone you carry with you, take [Your phone as a speaker](phone-as-speaker.md) instead: that one ends with the
music.

:::caution[Status: tested in simulation only]
Tested on emulated phones with Android 10, 16 and 17, which were restarted for that. Nobody has reported trying a real phone,
and nobody has let one run for days.
:::

## What you need

- The phone, with a charger that stays plugged in. Connect it to a loudspeaker with a cable or Bluetooth, or use its own
- The app on it, [connected to your computer](../android/index.md#connect-it). It has to be
  [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about): until there is one, take
  [a test build](../android/index.md#test-builds)
- The daemon, 0.2.0-rc.2 or newer, [set up for speakers on the
  network](phone-as-speaker.md#let-the-daemon-take-speakers)
- A computer that keeps its address. In your router's settings, give it a fixed one: if the address changes, the phone
  looks for it in vain

## Set it up

1. In the app on the phone, open **Room**, go to **This phone** and press **stay a speaker**.
2. Choose what it plays, and give it a name.
3. The app lists what Android still has to allow. Go through the list:
   - **Let it play while the phone sleeps**: press **Allow it**, and allow it.
   - **Let it start after a restart** (Android 15 and newer): press **Open the switch** and turn on **Audio Ninja**. If
     the switch is grey, see [below](#if-something-is-wrong).
   - **Turn off the PIN or pattern**: you find it in Android's settings, under **Security**. Leave it on if other people
     can get at the phone. It then starts only after someone has unlocked it.
   - **Keep it on a charger.**
4. Press **Make it a speaker**. Android asks once whether the app may show notifications: allow it.

The phone then shows only what it plays and how it does. You can turn off its screen.

## Check it worked

Play something, and restart the phone. It plays again a minute or two after it is on, without a touch.

## What your Android allows

| Android | After a restart |
|---|---|
| 10 to 14 | It starts by itself. The screen stays as it is |
| 15 and newer, with the switch on | The app opens by itself, and plays |
| 15 and newer, with the switch off | It shows **Tap to play as a speaker again**, and plays once someone taps that |
| Any, with a PIN or pattern | The same, but only once someone has unlocked the phone |

Android 15 forbids apps to start playing after a restart, and Android 17 keeps those silent that nobody has opened. What
may still open by itself is an app that may be shown on top of others, and that is what the switch is for. Audio Ninja
shows nothing on top of other apps.

## While it is a speaker

- **No Wi-Fi, or the computer is off**: it keeps trying, for as long as it takes.
- **Another app plays on the phone**: it is silent, and comes back when the other one has stopped.
- **The cable or Bluetooth speaker goes away**: it plays on through the phone itself.
- **Updating the app**: it starts again by itself, as after a restart.

It isn't among the recent apps, so that nobody swipes it away.

## Stop it

Open the app and hold **Hold to stop being a speaker** for two seconds. The phone is a remote control again.

## If something is wrong

- **The switch is grey, or Android says "Restricted setting"** → from Android 15 on, this is so for apps that don't come
  from a store → open Android's settings for the app (hold its icon, then **App info**), press **⋮** at the top and then
  **Allow restricted settings**. Try the switch again.
- **It doesn't start after a restart** → the phone waits for its PIN, or its maker keeps apps from starting → turn off
  the PIN, and look in Android's settings for the app for **Autostart** or **Background**. Xiaomi, Oppo, Vivo and Huawei
  have such switches. Open the app once after you have stopped it with **Force stop**.
- **It stops after hours with the screen off** → its maker ends apps to save the battery → in Android's settings for the
  app, set the battery to **Unrestricted**.
- **"Looking for the computer" doesn't go away** → the computer is off, has another address, or a firewall blocks the
  sound → see [Your phone as a speaker](phone-as-speaker.md#if-something-is-wrong).
- **It stutters with the screen off** → from Android 14 on, an app can keep the Wi-Fi quick only while the screen is on
  → in Android's developer options, turn on **Stay awake**, which leaves the screen on while it charges.
