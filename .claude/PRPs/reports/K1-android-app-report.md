# Report: K1 Android app

- **Plan**: [K1-android-app.plan.md](../plans/completed/K1-android-app.plan.md)
- **Branch**: `feat/K1-android-app`
- **Status**: built and tested in CI on emulated phones. Nobody has tried a real phone, and nothing is published

## What was built

- **`crates/android`**: the UI from `crates/gui/ui` in a Tauri 2 app for Android 10 (API 29) and newer, for 64-bit and
  32-bit ARM and x86-64. The application ID is `io.github.mr_u0b0dy.audioninja`: Tauri puts the underscore in the place of
  the hyphen by itself, so both apps have the same ID in their `tauri.conf.json`. No Google Play Services.
- **What only a phone needs in the UI** goes through `phoneApp()` (`src/phone.ts`): no daemon until one is chosen, saving
  a file, the browser for a release page, the licences, and the colours of the system's bars.
- **On every phone, the browser too**: the daemon picker is a button on top of Now playing, as in the mockup.
- **CI**: the job Android builds an `.apk` and an `.aab`, signed with a public test key, and tests the `.apk`. It runs for
  pull requests that change what only the Android app has, and nightly. The `.apk` is an artifact without a zip around it,
  so a phone's browser can download and open it. GitHub gives it only to people who are signed in.

## What was tested

With Playwright through the WebView's remote debugging, on the `.apk` that people get:

- **Android 16** (WebView 133): the first start, the keyboard, a missing and then the right code to a daemon at the network
  address of the computer, playing and pausing a file, Android's back button, the licences, the dialog that saves a file,
  a second start that remembers the daemon, light and dark with the bars around the app.
- **Android 10**: the app installs and opens. The emulator's WebView is from 2019 and can't draw the UI, so the app says
  that it needs a newer one. A phone gets that from its app store.

Not tested: a real phone, real Wi-Fi, a tablet, 32-bit ARM, choosing a file to send, a real browser opening from the app,
an update from one test build to the next.

## Decisions

- **A crate of its own** and not a mobile target in `crates/gui`: that would have to be a library too, which the desktop
  packages would build along for nothing.
- **Android's own bridge (`addJavascriptInterface`) instead of Tauri commands and plugins**: four small calls, no further
  dependency, and the UI doesn't take the phone for the desktop app.
- **Plain HTTP is allowed everywhere.** Android can't allow it for the home network only, and daemons have no certificates.
- **`targetSdk` 36**, although the Tauri CLI writes 37: with 37, Android 17 blocks the home network until someone allows
  it. K2 has to ask for `ACCESS_LOCAL_NETWORK` or use Android's picker for devices, and can then raise it. Google Play
  will want 37 at some time.
- **The test key is in the repository**, so that test builds update each other. It is worth nothing as a signature, and the
  docs say so. K6 needs a real one.
- **No backup** (`allowBackup="false"`): the daemons' codes would go to the cloud. They are in the WebView's storage
  until K2 moves them into the Keystore.
- **The launcher icon** is `assets/logo.png` on a dark ground. The version in one colour, for themed icons, is for M1.

## Licences

| New | Licence | In the app |
|---|---|---|
| AndroidX, Material Components, Kotlin and its coroutines, Jackson, and what they need | Apache-2.0 | Yes: `crates/android/java-libraries.txt`, and the build stops when one from somebody else gets in |
| Crates for Android only (`jni`, `ndk` and others) | MIT or Apache-2.0 | Yes, checked by `deny.toml`, which has the Android targets now |
| Tauri CLI, Gradle, the Android Gradle plugin | MIT or Apache-2.0 | No, tools |

The app has every licence text in it: Settings, About.
