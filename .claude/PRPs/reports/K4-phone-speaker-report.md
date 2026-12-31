# Report: K4 the phone as a speaker

- **Plan**: [K4-phone-speaker.plan.md](../plans/completed/K4-phone-speaker.plan.md)
- **Branch**: `feat/K4-phone-speaker`
- **Status**: built and tested in CI on emulated phones, whose sound goes nowhere. Nobody has tried a real phone, real
  headphones or real Wi-Fi, and nothing is published. The card also asks for measurements on two real phones: those are
  G1 and G2

## What was built

- **Three roles** under **Room → This phone** in the Android app: headphones, one speaker of the layout, stereo.
- **The same speaker as `audio-ninja-speaker`** (`crates/core/src/speaker.rs`), started from Kotlin over JNI
  (`crates/android/src/`). The daemon sees a network speaker like any other, `rtp:phone-…`.
- **A foreground service** (`PhoneSpeaker.kt`) of the kind `mediaPlayback` with the notification "Playing as …" and a
  button to stop. It holds the audio focus, and keeps the phone and its Wi-Fi awake.
- **The latency of the output, end to end**: `latency_ms` in the speaker's hello, and a daemon that sends the sound to that
  speaker earlier, up to 450 ms ahead. This is for every network speaker.
- **`speaker_port` in `GET /info`.**

## Decisions

- **The daemon's two options stay the switch.** Anyone in the network can connect a speaker and listen, so that is the
  owner's choice on the computer and not the app's. The app says which options are missing.
- **While the phone plays, its volume keys are its own**, as with any music on it. A headphone listener wants to be
  louder without making the room louder. The slider in the app is still the room's.
- **The buttons of headphones and of the lock screen are the whole room's**: there is one music, and a pause that only
  silences the phone would let the room run on. The way to stop only the phone is the button in its notification.
- **It ends** when headphones are unplugged, when another app takes the sound, after ten minutes without any, with the
  app, and when someone chooses another daemon. For a call it is silent, and stays in time.
- **AAudio's normal path and not the quick one.** Each frame has its time, so only the time that Android reports matters.
  The normal path takes less battery, holds better, and knows how late Bluetooth is.
- **Bluetooth headphones whose delay nobody reports** count as 200 ms, as in C3. Someone can set it by ear.
- **The Wi-Fi lock is the older kind.** The newer one works with the screen on only. From Android 14 on, Android takes the
  older for the newer one, so in the dark the Wi-Fi may save energy, and packets can come late.
- **The phone's id is random** and says nothing about the phone. Its name is the one it has in Android's settings.

## Found on the way

A live input that starts again because a network speaker has joined was sent only 22 to 45 ms ahead instead of 150: the
clock started before the input had anything. That was so before, and is fixed.

## What was tested

- **On every system** (`cargo test`): the speaker as the app uses it, against the daemon's own sender. It finds the
  daemon, plays in time, is silent and goes on, changes between a cable and Bluetooth, changes its role, and says
  goodbye. In the core, an output that is 260 ms slow plays in time, and one that goes away is opened again.
- **On emulated phones** with Android 10, 16 and 17 (`e2e-android/speaker.spec.ts`), with the `.apk` that people get, against
  a real daemon at the computer's network address:
RESULTS

Not tested: a real phone, headphones of any kind, Bluetooth, real Wi-Fi, how much battery it takes, the ten minutes, another
app that starts to play, phones whose maker ends apps in the background.

## Licences

| New | Licence | In the app |
|---|---|---|
| `jni` 0.21, which Tauri had brought already | MIT or Apache-2.0 | Yes: the list in the app is made from `Cargo.lock` |

`cpal` and what it needs for Android were in the core already.
