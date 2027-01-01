# Report: K5 a spare phone that stays a speaker

- **Plan**: [K5-spare-phone.plan.md](../plans/completed/K5-spare-phone.plan.md)
- **Branch**: `feat/K5-spare-phone-speaker`
- **Status**: built, and tested in CI on emulated phones, which were restarted for that. Nobody has tried a real phone. The
  24 hours that the card asks for are G2, and so is a maker's own way of ending apps

## What was built

- **Room → This phone → stay a speaker** in the Android app: what it plays, its name, and what Android still has to allow.
- **One screen for the speaker**, which fills the app until someone holds a button for two seconds.
- **`Permanent.kt`** keeps what it plays, starts it after a restart of the phone or an update of the app, and asks for a tap
  where Android allows no more.
- **`PhoneSpeaker.kt` for good**: no end after ten minutes, with unplugged headphones, or with a swipe. Android starts it
  again if the app is ended. Silent while another app plays, back within ten seconds after that.
- **The speaker without a window** (`attach` in `src/kotlin.rs`): cpal needs to know which app it is in, which so far only
  Tauri's window told it.

## What Android allows

| Android | After a restart | Source |
|---|---|---|
| 10 to 14 | A receiver may start the service | |
| 15, 16 | Not one that plays (`mediaPlayback`) | [Android 15](https://developer.android.com/about/versions/15/behavior-changes-15) |
| 17 | It would be silent and get no audio focus, unless it began while someone saw the app | [Android 17](https://developer.android.com/about/versions/17/changes/bg-audio) |
| All | Nothing before the PIN is typed | |

## Decisions

- **From Android 15 on the app opens itself**, and its window starts the service, as a tap would. That needs "display over
  other apps", one of the [few exceptions](https://developer.android.com/guide/components/activities/background-starts) for
  opening from the background. The app asks for it only here, and never draws over others.
- **No way around it with another kind of service.** `connectedDevice` may start after a restart on Android 15 and 16. But
  it isn't what this is, and Android 17 would silence it all the same.
- **The notification to tap comes every time**, and goes once the phone plays. Android doesn't say when it refuses to open an
  app, and some makers refuse more than Android does.
- **The button to stop is only in the app.** The notification of K4 has one, which here would be pressed by mistake.
- **Headphones aren't offered as a role.** Nobody wears a phone on the shelf.
- **Another app's sound goes first.** To take it back at once would make the phone useless for anything else.
- **The address of the computer stays as it was.** Finding it again by its name is not in the rest of the app either.

## What was tested

- **On emulated phones** with Android 10, 16 and 17 (`e2e-android/spare-phone.spec.ts`), with the `.apk` that people get,
  against a real daemon at the computer's network address. All of this passed on all three:
  - Set up in the app (on Android 10 through what the page calls, because its emulator's WebView is too old to draw it).
  - It goes on when headphones are unplugged.
  - Flight mode for 20 seconds and more, and the daemon off for 15 seconds and more: it comes back by itself, each time.
  - Forced into Android's deep sleep, on battery with the screen off: packets keep arriving for the 15 seconds of the test.
  - The app killed from outside: Android starts it again, and it plays. On Android 17 too, without a tap.
  - **A real restart**: it plays as the same speaker with nobody touching it. Android 10 does it without the app on the
    screen. 16 and 17 open the app, with the permission that someone gives in the settings. Without it, both show the
    notification, and a tap on that starts it.
  - Android 17 has nothing in its records about sound of the app that it silenced.
  - Opening the app afterwards changes nothing. A short press of the button doesn't end it, a long one does.
- **How closely in time after the restart**: one look each, seconds after it joined: 2.4 ms (Android 10), 27 ms (16) and
  0.02 ms (17). The one of 16 was still settling, as at each start; K4's test waits for that.
- **On every system**: the page's side (`spare-phone.test.tsx`), and the end of the speaker that a window has to wait for.
- **In Chromium**: pictures of both screens, and axe finds nothing serious in them.

The setup is tested with the permission given by `adb`, not in Android's settings.

Not tested: a real phone, real Wi-Fi, 24 hours, Android 11 to 15, a phone with a PIN, another app that plays, phones whose
maker ends apps in the background, the switch that is grey for apps from outside a store.

## Licences

`ndk-context` 0.1 (MIT or Apache-2.0) is named in `crates/android/Cargo.toml` now. cpal and Tauri had brought it already.
