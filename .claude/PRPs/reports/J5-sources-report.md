# Report: J5 Sources view

- **Plan**: [J5-sources.plan.md](../plans/completed/J5-sources.plan.md)
- **Branch**: `feat/J5-sources`
- **Status**: built; tested with the mock daemon and, in WebKitGTK on Linux, with the real daemon
  (null output, a local test station). Not opened in the packaged desktop app, on macOS, Windows
  or a phone; no real station, input or speakers

## What was built (`crates/gui/ui/src/`)

- `views/Sources.tsx` and one file per section in `views/sources/`:
  - **Phones and apps**: the daemon's receivers with a switch each, who is sending, and the ones
    this build lacks.
  - **This computer**: plays an input of the daemon's computer.
  - **Internet radio**: stations by address; play, remove; name and format learnt from the station.
  - **Music library**: folders, tracks with tags, play now or add, a whole folder too.
  - **Queue**: what is loaded, what comes next, what came before; play, remove, clear, reorder by
    dragging (mouse or finger) or with the arrow keys.
  - **Open file** and dropping files: sent one after another, with progress and a way to stop.
- `api/upload.ts`: an upload with `XMLHttpRequest`, for its progress, with `ApiClient`'s errors.
- `views/sources/uploads.ts`: uploads live outside React, so they go on when another view opens.
- `views/sources/desktop.ts`: the Tauri file dialog and window drops, nothing else knows of Tauri.
- `test/sources.ts`: the mock daemon's library, queue, receivers and inputs, for J7 and J8 too.
- `#/sources/queue` opens at the queue; Now playing's "Open queue" goes there.
- Desktop shell: the file dialog's audio filter now has `.iamf`, `.mp4` and `.oga`.

## Done when

| State | Test (`views/Sources.test.tsx`) |
|---|---|
| Loaded | Every section, and the daemon's answers to each control |
| Empty | No stations, no music folders, no inputs, empty queue |
| Error | A refused switch, move, play or track; a station that doesn't answer; a folder that is gone; inputs that can't be read; files that are refused |
| Unavailable | Receivers this build lacks, uploads turned off, a drive that isn't plugged in, the daemon away |

## Checked by eye (WebKitGTK, real daemon)

1280, 800 and 390 px, light and dark. A folder played and moved on by itself; a real mouse drag
reordered the queue; two dropped files, one stored and queued and one refused with the daemon's
reason; a test station played and got its name; one that answers 404 said so and left the queue.

## Decisions and deviations

- **Stations are kept on the device**, not the daemon: D2 has no list of them. Another phone has
  its own. No stations come with the app. Moving the list to the daemon needs an API.
- **"Recent files" in the mockup became the music library**: no API knows recent files, and the
  spec asks for browsing.
- **"Play this computer" became "Play this input"**: capturing everything a computer plays is D1.
  The view says so and hides the daemon's "System Audio Loopback" entry, which can't be recorded.
  **D1 must take that filter out** (`captureDevices` in `views/sources/files.ts`).
- **"Play" puts the item after what plays**, so the rest of the queue follows. A station that is
  in the queue already is played there.
- **"Any phone or app can play, without a code"** is said before a receiver is turned on (D3).
- **The desktop app on the daemon's computer plays files in place**, without the size limit or the
  copy. Its window gives only paths for dropped files, so with a daemon on another computer
  dropping says to use Open file.
- **A queue of any length** shows 100 items at a time, a folder too.
- **Receiver labels** are the daemon's ("DLNA / UPnP"), not the mockup's.
- **One new colour pair**: `--line` as secondary text on the dark "Playing" card, as in the mockup.
  The contrast test checks it.

## For later phases

- **D4, D5, D6**: a receiver with the id `airplay`, `spotify`, `snapcast` or `sendspin` replaces its
  "isn't in this build" line by itself. An id the app doesn't know gets a row as well.
- **J8**: choosing library folders, upload limits, deleting an upload, receiver names, ports and
  the takeover policy. The "No music folders yet" text gives a command until then.

## Not tested

- Real phones sending files, uploads over a slow network, touch dragging on a device.
- The desktop app's dialog and window drops, except with a stand-in for Tauri.
- Real inputs and radio stations.

## Licences of new dependencies

None.
