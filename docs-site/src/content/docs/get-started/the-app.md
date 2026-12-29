---
title: The App
---

Audio Ninja has one app. It opens in its own window on Linux, macOS and Windows, and in any browser on
your network. Both are the same: see [Open it](#open-it). Everything it shows comes from the daemon,
and the daemon saves every change (see [Configuration](../reference/configuration.md)). Its look is described in the
[UI spec](../design/ui-spec.md).

## Open it

Start the daemon first: `audio-ninja-daemon`, or `make run-daemon` in the source folder.

- **In a browser on the same computer**: go to `http://localhost:8080`. The daemon also shows the
  address when it starts.
- **On a phone, tablet or another computer**: turn on
  [remote access](../reference/configuration.md#remote-access-and-the-api-token), then open the address of the
  daemon's computer with `:8080` after it, such as `http://192.168.1.20:8080`. The app asks for the
  code. To see it, run `audio-ninja token show` on the daemon's computer.
- **As a desktop app**: `make run-gui`, or `target/release/audio-ninja-gui` after `make release`.

If the page says that the daemon was built without the app, run `make ui` (it needs Node.js 22.12 or
newer) and build the daemon again. `make run-daemon`, `make release` and `make install` do that for you.

Only the desktop app can open the system's file dialog and play files from where they are. A browser
sends them to the daemon's computer instead (see [Sources](#sources)). A page in a browser controls the
daemon it came from; for another one, open that one's address.

It was tried with simulated sound only, on Linux.

## What is in it

- **Views**: Now playing, Sources, Room, Sound, Calibrate, Health and Settings, in the rail on
  the left. In a narrow window the rail shrinks to icons, and under 600 px it becomes tabs at the
  bottom, with Sound, Calibrate, Health and Settings under **More**.
- **Player**: play or pause, what is playing, how far along it is, and the volume. It sits at the
  bottom of every view but Now playing. In a phone-sized window the bar has only play and the
  title.
- **Now playing**: the title, artist and cover when they are known, where the sound comes from and
  what it plays on, previous and next in the queue, a slider for the place in the file (drag it, or 5
  seconds per arrow key), the volume,
  and the next three items of the queue.
- **Sources**: everything that can play, and the queue. See [Sources](#sources) below.
- **Room**: your speakers, what each one plays on, the stereo zones, and the
  [layout editor](#the-layout-editor).
- **Sound**: a listening mode, and each step the sound goes through. See
  [The Sound view](#the-sound-view).
- **Calibrate**: measure the room with a microphone and correct it.
- **Health**: whether every output works and is in time. See [Health](#health).
- **Settings**: other daemons, phones, the theme, outputs, receivers and music folders. See
  [Settings](#settings).
- **First setup**: opens by itself while the daemon has no speakers. See [The first setup](#the-first-setup).
- **Keyboard**: Space plays and pauses while no button, link or field is selected. Tab reaches
  everything.
- **Theme**: Light, Dark or System, in Settings.
- **Daemons**: the dot at the bottom of the rail (top of **More** in a narrow window) says whether
  the app is connected. Click it to choose another daemon or add one.

### The room plan

Now playing shows the speakers of the [layout in use](../room/saved-layouts.md) from above, with you in the
middle and the front at the top.

| On the plan | What it is |
|---|---|
| Circle | A speaker at ear level. Its distance from you is to scale |
| Diamond on the inner ring | A height speaker |
| Small circle outside the ring | A low speaker, near the floor |
| Rectangle | A subwoofer |
| Dashed box | A stereo zone |
| Glow | Its sound: the louder, the wider |
| Outline only | Quiet for a second or more while something plays |
| Dark, no glow | Nothing plays |

Hover over a speaker for its full name. With the keyboard, Tab goes to the plan and the arrow keys
move between speakers. In a phone-sized window the plan has no labels.

### Sources

| Section | What it does |
|---|---|
| **Open file** (top right) | Plays files of the device you hold. The first plays now, the others follow it |
| **Phones and apps** | A switch for each [receiver](../listen/receivers.md), [Music Assistant and Snapcast](../listen/music-servers.md) included, and who is playing through it. All are off until you turn them on. Ones your build doesn't have say so |
| **This computer** | Plays [everything the computer running Audio Ninja plays](../listen/live-input.md#what-the-computer-plays), or one of its inputs: a line in, a microphone |
| **Internet radio** | Your stations: paste a stream's address and click **Add**. A station's name shows once it has played. The list is kept on this device |
| **Music library** | The [music folders](../listen/music-library.md) on the computer running Audio Ninja, and the files you sent it. Click a track to play it now, or **+** to add it to the end of the queue; a folder has **Play all** and **+** for everything in it |
| **Queue** | What plays, and what comes next. Click an item to play it, drag its handle to move it, or press the up and down arrow keys on the handle |

Playing something now puts it after what is playing, so the rest of the queue still follows.

**Files from your device** are sent to the computer running Audio Ninja, kept there for
[a while](../listen/music-library.md#where-uploads-go-and-for-how-long), and added to the queue. You can
open another view while they are on their way, but closing the app or the page stops them. In a
browser you can also drop files on the page. In the desktop app on the computer that runs Audio
Ninja, files play from where they are, without a copy, whether you open or drop them. In the
desktop app connected to another computer, use **Open file**: dropping doesn't work there.

### The Room view

The plan on the left, a row per speaker on the right. In a phone-sized window it is a list: tap a
speaker for the rest.

| In a row | What it is |
|---|---|
| Plays on | The output and channel. Press it to change them, the trim (−60 to +12 dB) and the delay (0 to 500 ms). For Snapcast clients and network speakers, **Sent as** picks the codec |
| Use it as one speaker | Shown for a [Bluetooth output](../speakers/bluetooth.md#as-one-speaker). Tick it to accept that everything else plays later to stay in time with it. **Bluetooth delay** says by how much |
| Plays a stereo mix | Its output is a Bluetooth speaker that isn't used as one speaker. Press the output to change that |
| Not wired | It is silent until you give it an output |
| Not found | Its output isn't there now. It plays again when the output is back |
| Not connected | The daemon knows the output, but it is off or away |
| No channel left | Wired automatically, and the output has too few channels. The other speakers play its sound |
| Level | Its live level, over the top 60 dB |
| Test | A 1 kHz tone on that speaker only, until you press **Stop** or leave the view. Pause the music first |

Until you wire a speaker yourself, all of them share the default output. Wiring one writes down the
others as they are now; the form says when that changes what you hear. **Wire automatically** goes
back, and forgets trims, delays and room correction.

**Stereo zones** play a stereo mix of everything: DLNA and Google Cast speakers, network streams and
Bluetooth speakers. Each has a switch and says how far behind the room
it is.

**Headphones** lists the listeners that [ask for a headphone mix](../speakers/network-speakers.md#headphones-and-stereo-mixes)
while they are connected. Network speakers started with another `--mode` are in a list of their own
below. Neither needs wiring, and a speaker that plays a mix can't be wired until it stops asking.

**Layout** switches between your [saved layouts](../room/saved-layouts.md), also while music plays.

### The Sound view

**Listening mode** sets loudness and compression together. It changes nothing else.

| Mode | Loudness target | Compression |
|---|---|---|
| Music | Off | Off |
| Movie | −23 LUFS | Cinema, 2:1 |
| Night | −23 LUFS | Music, 4:1 |
| Clear dialogue | −23 LUFS | Speech, 3:1 |
| Custom | Whatever you set below | Whatever you set below |

Below it are the steps in the order the engine takes them:

1. **Mix**: for an IAMF file with several mixes, which one plays. The file goes on from the same
   place. If it came from the queue, press Next when you want the queue to go on.
2. **Loudness**: [compression](../sound/drc.md), and one [loudness](../sound/loudness.md)
   for every title.
3. **Spread**: whether stereo and mono play on the front speakers or
   [fill the room](../room/any-mix.md#stereo-in-a-surround-room).
4. **Output**: the headroom the limiter keeps, and **Headphones mode**, which turns everything the
   daemon plays into a headphone mix.
5. **Room correction**: what the [calibration](../room/calibration.md), or your own trims and
   delays, do now.

**Peak** is the loudest sample of the last second, over all channels, after the volume. **Reset to
defaults** puts every step back but leaves the volume.

### The Calibrate view

Four steps: choose the microphone, measure, review, apply or export. See
[Room Calibration](../room/calibration.md#in-the-app).

### The layout editor

**Room → Edit layout** opens the layout in use.

- **Move a speaker**: drag it on the plan, or select it and type its angle, height and distance. Up
  and Down in a field change the number a step at a time. A drag goes in steps of 1° and 5 cm.
- **Standard position**: the place content is mixed for, by its ITU-R BS.2051 label. Choosing one
  moves the speaker there. If yours stands a little off, drag it afterwards: it keeps the label, and
  [plays that channel directly](../room/any-mix.md).
- **Bass**: whether the selected speaker is small, its crossover, each subwoofer's level and delay, and
  the LFE channel's gain. This belongs to the speakers and not to the layout, so it applies at once.
  See [Bass management](../room/bass-management.md).
- **Add speaker** puts one in the widest gap. Give it a standard position before the first save, and
  it also gets the usual short name (`TFL`), which its wiring goes by from then on.
- **Start from a preset**: any of the [ready-made layouts](../room/preset-layouts.mdx). Search by name, or by
  the standard's (`4+5+0`).
- **Save layout** applies at once if the layout is in use. A new one is only saved: **Use this
  layout** plays on it.
- **Import a file**, **Export** and **Delete layout** do the same as the
  [commands](../room/saved-layouts.md#share-a-layout). An export goes to your downloads folder.

Changes you haven't saved stay while you look at another view, until you close the app.

### The first setup

It opens by itself on the home view when the daemon has no speaker layout yet, or when this device has
never reached a daemon. **Skip setup** closes it for good; **Settings → Set up the speakers again**
opens it again.

1. **Connect**: goes on by itself as soon as a daemon on this computer answers. For another computer, type
   its address and [code](#controlling-another-computer).
2. **Speakers**: pick an output. The app suggests a layout with no more speakers than the output has
   channels; **Choose another layout** lists the others that fit. Network speakers count as one choice
   together. This replaces the layout and wiring in use; [saved layouts](../room/saved-layouts.md) stay.
3. **Hear it**: play a tone on each speaker. If two are the wrong way round, choose where one of them
   should play and they swap places. For speakers on one output that was wired automatically, swap the
   cables or change the channel in Room. **Calibrate now** measures the speakers with a microphone;
   you can skip it.
4. **Play something**: on to Sources.

An output that is stereo until asked for more, as most HDMI outputs are, is opened with the channels
the layout needs.

### Health

One line says whether anything needs attention. Below it are the largest sync error, the dropouts
and what the daemon uses (CPU and memory are measured on Linux only), then a row per output.

| In a row | What it is |
|---|---|
| Latency | From the daemon to your ears, as the output reports it. For a stereo zone, how far behind the room it is |
| Sync error | How far the output is from the shared clock while something plays. Under 5 ms is fine |
| Dropouts | Times the output ran dry since it was opened |
| Status | In sync, out of sync, not found, not connected, silent. **Fix** opens Room |
| Details | Where the latency comes from, the format, clock drift, dropped samples, device errors |

"—" means that nothing was measured. **Network speakers have no sync error**: they follow the daemon's
clock by themselves and don't report how close they are.

**Save a diagnostics report** puts a file with the outputs, their counters, the layout and the wiring in
your downloads, for a bug report. It has no code, file names, music folders or setup file path. It
does have the names of your outputs and speakers.

### Settings

| Section | What it holds |
|---|---|
| Daemons | The computers this device can control, and **Add a daemon** |
| Phones and other computers | Whether others on the network can control this daemon and, if so, the code they need. **New code** signs all of them out |
| Theme | Light, Dark or System |
| Outputs and inputs | The output your speakers share unless they are wired one by one, and the inputs found |
| Play from a phone | [Receivers](../listen/receivers.md), on or off, the name that apps show, the port, and who wins when two play. While one is on, any device on the network can play to it and change the volume. For Snapcast, the port is the server's; its address is set with [`audio-ninja receivers`](../listen/music-servers.md#snapcast) |
| Music library | [Folders](../listen/music-library.md) of the daemon's computer, and whether other devices may send files. Sent files are deleted after a while: choose when, and how much space they may take |
| Saved setup | Where the daemon keeps its setup |
| About | The daemon's version |

The network switch itself isn't in the app: start the daemon with
[`--bind`](../reference/configuration.md#remote-access-and-the-api-token) or set it in the setup file.

### Controlling another computer

1. On that computer, start the daemon with [remote access](../reference/configuration.md#remote-access-and-the-api-token)
   on, and run `audio-ninja token show` to see its code. The app there can also make a new one:
   **Settings → Phones and other computers → New code**.
2. In the desktop app, open **Settings → Add a daemon**, and type the computer's address (such as
   `192.168.1.20`) and the code. In a browser, open `http://192.168.1.20:8080` and type the code.

The app tries the address and code before it switches, and remembers both on this device. If the
code changes, the app asks for the new one. **Forget** removes a daemon and its code from the list.
