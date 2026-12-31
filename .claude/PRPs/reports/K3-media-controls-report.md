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
- **On Android 10 and 11 the back button leaves the app open behind the home screen**, as newer versions do by
  themselves. It would end the controls otherwise.

## What was tested

RESULTS

## Licences

| New | Licence | In the app |
|---|---|---|
| OkHttp 5.3 and Okio 3.16, for the WebSocket and the API calls | Apache-2.0 | Yes: `crates/android/java-libraries.txt` |
| `androidx.startup`, which OkHttp needs | Apache-2.0 | Yes, as AndroidX |
