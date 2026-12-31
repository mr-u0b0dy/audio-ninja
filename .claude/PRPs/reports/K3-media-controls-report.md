# Report: K3 media controls

- **Plan**: [K3-media-controls.plan.md](../plans/completed/K3-media-controls.plan.md)
- **Branch**: `feat/K3-media-controls`
- **Status**: built and tested in CI on emulated phones. Nobody has tried a real phone, and nothing is published

## What was built

- **A media session** (`Remote.kt`) with title, artist or source, cover, progress, play, pause, next, previous and
  seeking. The lock screen, the notifications and the quick settings use it.
- **The volume keys** change the daemon's volume in steps of 2 dB from silent to 0 dB: while the app is in front, and
  anywhere while something plays.
- **A foreground service** (`Controls.kt`) that holds the notification. It begins while the app is in front and something
  plays, and ends ten minutes after the sound, when the app is swiped away, or when the daemon wants another code.
- **A connection of its own** (`Daemon.kt`): the live events for what plays, and the API for what someone presses. It
  comes back by itself after 1 to 30 seconds, or at once when the screen or the network does.
- **The page lets go of the daemon** while the app isn't in front, since the service now keeps the app running.

## Decisions

- **Android's own classes and no Media3**: Media3 wants a player, and there is none on the phone.
- **The service is of the kind `connectedDevice`.** `mediaPlayback` is for an app that plays by itself, and Android's
  rules for that kind get stricter with each version. Android's definition, "interactions with external devices that
  require a … network connection", is what happens here.
- **No question to the user.** Android shows media controls without the permission for notifications.
- **The code comes from the vault of K2** when it is needed, and is only ever in memory.
- **Changing the volume reads the settings first**: `POST /processing` replaces all of them, and the phone's copy could
  be old.
- **Battery**: the position isn't followed with the screen off, and with nothing playing there is no connection then.
  While something plays, the daemon's sign of life comes every 15 seconds. How much that costs wasn't measured.
- **The buttons of Bluetooth headphones aren't ours.** Android gives them to the app that last played sound on the phone.
  Apps get around that by playing silence, which costs battery and takes the headphones from other apps.
- **Swiping the app away ends the controls**, because Tauri ends the app with its window.
- **The back button on the first view leaves the app open** behind the home screen, as the home button does. Tauri would
  end the app, and the controls with it.

## What was tested

On the `.apk` that people get, on emulated phones with Android 10, 16 and 17, locked with a PIN, against a real daemon at
the computer's network address (`e2e-android/controls.spec.ts`):

- **Nothing shows until something plays**, and then the title, the artist and the cover do, on the lock screen too.
  Nobody is asked anything.
- **Play, pause and next**, pressed on the lock screen, and play in the notification with the app closed by the back
  button.
- **The volume keys**: with the app in front, also while paused, and on the lock screen.
- **A keyboard's media keys** while the page has the focus. A WebView keeps them to itself otherwise.
- **Paused, with a dark screen**: the app doesn't notice that the daemon plays again, so it has let go. It does once the
  screen is on.
- **A daemon that stops** shows as connecting, and is found again once it is back.
- **The code** is in no file of the app.
- **Swiping the app away** ends the session and the notification.

On the lock screen Android ignored one press in some runs, as it does with those of a pocket. The test presses again.

Not tested: a real phone, real Wi-Fi, how much battery it costs, the ten minutes, previous and seeking from the lock
screen, a phone that is off for hours, phones whose maker changed the lock screen.

Android 17's emulator writes "This phone" on the controls, where Android 16 has "Other device". The session says the same
to both. A name there would take a route of Android's media router, which K4 could add.

## Licences

| New | Licence | In the app |
|---|---|---|
| OkHttp 5.3 and Okio 3.16, for the WebSocket and the API calls | Apache-2.0 | Yes: `crates/android/java-libraries.txt` |
| `androidx.startup`, which OkHttp needs | Apache-2.0 | Yes, as AndroidX |
