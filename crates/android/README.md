# Audio Ninja for Android

The app from [`crates/gui/ui/`](../gui/ui/) in an Android app (Tauri 2), for Android 10 and newer. It needs no Google Play
Services. [Android app](../../docs-site/src/content/docs/android/index.md) says how to install and use it.

- **`src/lib.rs`** opens the window. The UI talks to the daemon by itself.
- **`src/speaker.rs`** makes the phone a speaker of the room, with the core's `speaker.rs`, which `audio-ninja-speaker`
  uses too. It knows nothing of Android, so its tests run on every system. `src/kotlin.rs` is how Kotlin calls it.
- **`gen/android/`** is the Android project. `cargo tauri android init` made it once; since then it is ours, and
  committed.
  - `Bridge.kt` is what the UI asks of Android: the bars' colours, saving a file, the browser, the licences, and with
    the two below the network and the codes.
    `ui/src/phone.ts` has its other side. On a phone, `phoneApp()` is there; in a phone's browser it isn't.
  - `Finder.kt` looks for daemons that announce themselves (`_audio-ninja._tcp`).
  - `Vault.kt` keeps the daemons and their codes, encrypted with a key in Android's Keystore.
  - `Remote.kt` is Android's media session for what the daemon plays: the lock screen and the volume keys use
    it. `Controls.kt` is its notification and the foreground service that keeps it alive, and `Daemon.kt` its own
    connection to the daemon.
  - `PhoneSpeaker.kt` is the foreground service that the phone as a speaker lives in, with its notification: what Android
    and the person allow it. `SpeakerCore.kt` is the Rust above.
  - `Permanent.kt` keeps that up on a spare phone: it starts it again with the phone, and knows what Android has to allow.
  - `PhoneMicrophone.kt` is the phone as the microphone of a calibration, for one recording at a time and only while the
    app is in front. `crates/daemon/src/phone_mic.rs` is its other side.
  - `MainActivity.kt` keeps the app clear of the bars, the camera and the keyboard.
- **`tauri.conf.json`** has the version, which `scripts/check-version.sh` compares, and the same security policy as the
  desktop app, which a test compares. Its app ID is the desktop app's too: Android allows no hyphen, so there it is
  `io.github.mr_u0b0dy.audioninja`.

On other systems this crate has no window and no Android, so `cargo build --workspace` works without the Android SDK.

## Build it

You need the [Android SDK and NDK](https://developer.android.com/studio), a JDK (17 or newer), Node.js 22.12 or newer,
and:

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install --locked tauri-cli --version "^2"
cargo install --locked --features cli cargo-about
export ANDROID_HOME=~/Android/Sdk
export NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* | tail -n 1)"
make ui-deps
scripts/build-android.sh
```

It writes `audio-ninja-android-test.apk` and `.aab` to `target/android/`. For one kind of phone only, which is faster, add
`aarch64`.

CI does the same in the job **Android**, and keeps the `.apk` for three months.

## The test key

`gen/android/test.keystore` signs the test builds. It is public, password included (`android`), so that each test build
installs over the one before. It says nothing about who made a file.

## The release key

`scripts/build-android.sh --release` builds the app without a signature and without the debugging that the tests need.
`release.yml` signs it with `scripts/sign-android.sh`, and `packaging/android/try-release.sh` opens it on an emulated phone.
The key is the maintainer's: [Release process](../../docs-site/src/content/docs/developers/releasing.md#the-key-of-the-android-app)
says how to make and keep it.

## Things to know

- **Plain HTTP is allowed** (`network_security.xml`), because a daemon in the home network has no certificate. Android can
  allow that for everything or for names, but not for "the home network".
- **Android 17 blocks the home network** for apps with `targetSdk` 37 until someone allows it (`ACCESS_LOCAL_NETWORK`).
  The app asks when it starts. A daemon that can't be reached for this reason looks like one that is off, so the app asks
  Android first (`network` in `Bridge.kt`).
- **The camera is the page's**: `getUserMedia` in the WebView, for which the page needs a safe origin, and
  `http://tauri.localhost` is one. The [qr](https://github.com/paulmillr/qr) package finds the code. Android's own
  scanners need Google Play Services.
- **The service of the controls is of the kind `connectedDevice`**, not `mediaPlayback`: it plays nothing itself, it is
  connected to something that does. That kind needs a permission such as `CHANGE_NETWORK_STATE`, which nobody is asked
  for. The phone as a speaker has a service of its own, which is `mediaPlayback`.
- **Android starts no foreground service from the background.** So the controls begin only while the app is in front and
  something plays, and stay for ten minutes after the sound has stopped.
- **The buttons of Bluetooth headphones only get here while the phone is a speaker.** Android gives them to the app that
  last played sound on the phone. Playing silence would change that, but costs battery and takes the headphones. The
  media session has local volume then, so that the volume keys are the phone's own.
- **The speaker plays through AAudio's normal path**, not the quick one: each frame has its time, so all that counts is
  that the time Android reports is right. It comes with less battery, and Bluetooth reports it too.
- **A speaker that starts with the phone** can't start its service itself from Android 15 on, which forbids
  `mediaPlayback` after a restart. Android 17 also [silences a
  service](https://developer.android.com/about/versions/17/changes/bg-audio) that began while nobody saw the app, and gives it
  no audio focus. So the app opens itself, which needs `SYSTEM_ALERT_WINDOW`, and the window starts the service.
- **Without a window, nobody has told Rust which app this is**, and cpal wants to know. Tauri does it once the window comes and
  fails if somebody else has. `attach` and `detach` in `src/kotlin.rs` see to that.
- **The Wi-Fi lock works with the screen on only** from Android 14 on. Before, it did in the dark too.
- **The page lets go of the daemon while it isn't in front** (`DaemonProvider.tsx`): the service keeps the app running,
  and the page's connection would run on for nobody.
- **When Android ends the window, Tauri ends the app**, and the controls with it.
- **The version has a number too**, by which Android tells newer from older. `build-android.sh` makes it: 0.2.0-rc.2 is
  200002, and 0.2.0 is 200099. It must never go down.
- **Test builds can be looked into over USB**: `chrome://inspect` on a computer. The tests need that.
