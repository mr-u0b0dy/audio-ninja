---
title: The app
---

What is on each screen of the app, and what every control does. To set it up for the first time, follow the
[quick start](quick-start.md). If something here is missing in yours, it came with
[a newer version](update.md#which-version-a-page-is-about).

:::caution[Status: tested in simulation only]
Every change is tested in a browser on Linux, with simulated sound. The desktop window has only been tried on Linux,
and the Android app only on an emulated phone.
:::

## Open it

The daemon has to run first. The app is the same everywhere:

| Where | How |
|---|---|
| A browser on the daemon's computer | `http://localhost:8080` |
| A phone, a tablet or another computer | [Let other devices in](phone-and-other-computers.md) first, then the address of the daemon's computer, such as `http://192.168.1.20:8080` |
| An Android phone or tablet, as an app | The [Android app](../android/index.md) |
| A window of its own | `audio-ninja-gui`, once you have [built it](install.md#add-the-desktop-window). The Windows and macOS installers have it, as **Audio Ninja** |

The daemon saves what you change. Only the theme, the list of radio stations and the daemons you added stay on the device
in your hand.

## What is in it

| View | What it is for |
|---|---|
| [Now playing](#now-playing) | What plays, and where in the room the sound is |
| [Sources](#sources) | Everything that can play, and the queue |
| [Room](#the-room-view) | Your speakers and what each one plays on |
| [Sound](#the-sound-view) | Bass and treble, loudness, headphones and the other steps the sound goes through |
| [Calibrate](#the-calibrate-view) | Measuring the room, and where the speakers stand, with a microphone |
| [Health](#health) | Whether every output works and is in time |
| [Settings](#settings) | Other daemons, the theme, outputs, receivers and music folders |

They are in a list on the left, which shrinks to icons in a window under 1024 pixels wide. Under 600 pixels, as on a
phone, there are tabs at the bottom instead, with the last four views under **More**.

- **The player** is at the bottom of every view but Now playing: play or pause, stop, what plays, how far along it is,
  and the volume. A window under 1024 pixels wide has no stop there, and a phone only play and the title. **Now playing**
  has them all.
- **The dot** at the bottom of the list says whether the app is connected. Press it to choose another daemon. On a
  phone it is on top of **Now playing** and **More**.
- **Keyboard**: Space plays and pauses while nothing else is selected. Tab reaches everything.

## Now playing

The title, artist and cover, if they are known. Below them:

- **The format**: how many channels the music has and where it plays, such as "Stereo → your 5.1 room. 48 kHz."
- **The place in the file**: drag it, or use the arrow keys for 5 seconds each. Radio and live inputs show "Live" instead
- **Previous**, **Play** and **Next**
- **Shuffle** and **Repeat**, on both sides of them: [what they do](../listen/queue.md#shuffle-and-repeat)
- **Stop**: a file goes back to its start. A radio station or a live input goes on with what is on when you press
  **Play**, as after a pause. The queue stays where it is
- **The volume**, from silent to 0 dB, which is full. A new setup starts at −20 dB
- **Up next**: the next three items of the queue

### The room plan

Your room from above, with the main seat in the middle and the front at the top.

| On the plan | What it is |
|---|---|
| Dot | You |
| Circle | A speaker at ear level. Its distance from the main seat is to scale |
| Diamond on the inner ring | A height speaker |
| Small circle outside the ring | A low speaker, near the floor |
| Rectangle | A subwoofer |
| Dashed box | A stereo zone |
| Glow | Its sound: the louder, the wider |
| Outline only | Quiet for a second or more while something plays |
| Dark, no glow | Nothing plays |
| A red battery | The speaker's [battery](../speakers/battery.md) is low |

Hover over a speaker for its full name. With the keyboard, Tab goes to the plan and the arrow keys move between speakers.

**Change seat** under the plan [centres the sound somewhere else](../room/follow-the-listener.md): tap where you sit.
Seats that you save have a button there.

## Sources

| Section | What it does |
|---|---|
| **Open file**, at the top right | Plays files of the device in your hand. If you pick several, the first plays now and the others follow |
| **Phones and apps** | A switch for each [receiver](../listen/receivers.md), [Music Assistant and Snapcast](../listen/music-servers.md) included, and who plays through it. All are off at first |
| **This computer** | Plays [everything the daemon's computer plays](../listen/live-input.md#what-the-computer-plays), or one of its inputs, such as a line in or a microphone. **Reduce background noise** [cleans up](../sound/clean-live-input.md) an input |
| **Internet radio** | Your stations: paste a stream's address, or a [playlist link](../listen/streams-and-queue.md#playlist-links), and press **Add**. A station's name shows once it has played |
| **Music library** | The [music folders](../listen/music-library.md) on the daemon's computer, and the files you sent it. [Search it](../listen/search.md), or browse by **Folders**, **Artists** or **Albums**. Press a track to play it now, or **+** to add it to the end of the queue, or of the playlist you choose in **+ adds to**. An open folder, artist or album has **Play all**, and **+** for everything in it |
| **Playlists** | What you [saved under a name](../listen/playlists.md). Press one to open it. **Play** plays it in place of the queue |
| **Queue** | What plays and what comes next. Press an item to play it. Drag its handle to move it, or press the up and down arrow keys on the handle. On top are shuffle and repeat, **Save**, which makes a playlist of it, and **Clear** |

Whatever you play now goes in after what is playing, so the rest of the queue still follows. Only a playlist takes the
place of the queue.

### Files from your device

A browser sends them to the daemon's computer, which keeps them for
[a while](../listen/send-files.md#where-uploads-go-and-for-how-long). You can open another view meanwhile, but closing
the page stops them. In the desktop app on the daemon's own computer, files play from where they are, one at a time.

You can also drop files on this view. That adds them to the end of the queue, and doesn't start them. In a desktop app
connected to another computer, dropping doesn't work.

## The Room view

The plan of the room, and a row for each speaker. On a phone, tap a speaker for the rest of its row.

| In a row | What it is |
|---|---|
| Plays on | The output and channel. Press it to change them, the trim (−60 to +12 dB) and the delay (0 to 500 ms). For Snapcast clients and network speakers, **Sent as** picks the codec |
| Level | Its live level, over the top 60 dB |
| Test | A tone on that speaker only, 1 kHz or 50 Hz on a subwoofer, until you press **Stop** or leave the view. Pause the music first |
| Fix | Takes the place of **Test** while the speaker is silent, and opens its wiring |

Red words say that something is wrong:

| It says | What it means |
|---|---|
| Not wired | It is silent until you give it an output |
| Not found | Its output isn't there now. It plays again when the output is back |
| Not connected | The daemon knows the output, but it is off or away |
| No channel left | Wired automatically, and the output has too few channels. The other speakers play its sound |
| Plays a stereo mix | Its output is a Bluetooth speaker that isn't used as [one speaker](../speakers/bluetooth.md#as-one-speaker) |

- **Wiring**: until you wire a speaker yourself, all of them share the default output. The first one you wire fixes the
  others where they are, and the form says when that changes what you hear. **Wire automatically** goes back, and forgets
  trims, delays and room correction.
- **Bluetooth**: **Use it as one speaker** accepts that everything else plays later, to stay in time with it.
  **Bluetooth delay** says by how much.
- **Stereo zones** play a stereo mix of everything: DLNA and Google Cast speakers, network streams and Bluetooth speakers.
  Each has a switch and says how far behind the room it is.
- **Batteries**: a speaker that reports [how full its battery is](../speakers/battery.md) shows it in its row.
- **This phone**, in the Android app only, makes the phone [a speaker](../speakers/phone-as-speaker.md), or a spare one
  [a permanent speaker](../speakers/spare-phone.md).
- **Headphones** lists the listeners that
  [ask for a headphone mix](../speakers/network-speakers.md#headphones-and-stereo-mixes), while they are connected.
  Network speakers that chose another mix are in a list of their own. Neither needs wiring.
- **Layout** switches between your [saved layouts](../room/saved-layouts.md), also while music plays.

## The layout editor

**Room → Edit layout** opens the layout in use.

| Control | What it does |
|---|---|
| The plan | Drag a speaker to where it stands, in steps of 1° and 5 cm |
| Angle, Height, Distance | The same as numbers, seen from your seat: 0° is straight ahead, minus is left, and height is up from ear level |
| Standard position | The place in the ITU-R BS.2051 standard that music and films are mixed for. Choosing one moves the speaker there. If yours stands a little off, drag it afterwards: it still [plays that channel directly](../room/any-mix.md) |
| Subwoofer | Tick it if the speaker is one |
| Bass | Whether the speaker is small, its crossover, the level and delay of each subwoofer, and the gain of the LFE channel. See [Bass management](../room/bass-management.md) |
| Add speaker | Puts one in the widest gap. Give it a standard position before you save for the first time, and it also gets the usual short name, such as `TFL` |
| Start from a preset | Any of the [ready-made layouts](../room/preset-layouts.mdx). Search by name, or by the standard's, such as `4+5+0` |
| Save layout | Applies at once if the layout is in use. A new one is only saved: **Use this layout** plays on it |
| Import a file, Export, Delete layout | The same as the [commands](../room/saved-layouts.md#share-a-layout). An export goes to your downloads folder |

Changes you haven't saved stay while you look at another view, until you close the app. Bass is the exception: it belongs
to the speakers and not to the layout, so it applies at once.

## The Sound view

**Listening mode** sets loudness and compression together, and nothing else:

| Mode | Loudness target | Compression |
|---|---|---|
| Music | Off | Off |
| Movie | −23 LUFS | Cinema, 2:1 |
| Night | −23 LUFS | Music, 4:1 |
| Clear dialogue | −23 LUFS | Speech, 3:1 |
| Custom | What you set below | What you set below |

**Tone** has [bass, treble and an equalizer](../sound/tone.md), to your taste. A tick turns them off and keeps the
settings.

Then come the steps, in the order the sound goes through them:

| Step | What you can change |
|---|---|
| Mix | For an [IAMF](../processing/iamf.md) file with several mixes, which one plays. The file goes on from the same place. If it came from the queue, press **Next** when you want the queue to go on |
| Loudness | [Compression](../sound/drc.md), and [the same loudness](../sound/loudness.md) for every title |
| Tone | Nothing here: it says what you set above |
| Spread | Whether stereo and mono play on the front speakers or [fill the room](../room/any-mix.md#stereo-in-a-surround-room) |
| Output | The headroom the limiter keeps, and **Headphones mode**, which turns everything the daemon plays into a [headphone mix](../sound/headphones.md), and [whose ears](../sound/headphones.md#use-other-ears) that is for |
| Room correction | Nothing here: it says what the [calibration](../room/calibration.md), or your own trims and delays, do now |

**Room noise** below them plays a little louder [while the room is noisy](../sound/room-noise.md). It is off until you turn
it on. **Hum at your seat (experimental)** plays the [opposite of a steady hum](../sound/anti-noise.md). It is only there
if the daemon was built with it.

**Peak** is the loudest sample of the last second, over all channels, after the volume. **Reset to defaults** sets every
step back but leaves the volume.

## The Calibrate view

Four steps: choose the microphone and the speakers, measure, review, and apply. See
[Calibration](../room/calibration.md#in-the-app). In the Android app, the microphone can be
[the phone's](../room/phone-microphone.md).

After a calibration, **Where your speakers stand** can [find their places](../room/measured-positions.md) with the same
microphone.

## Health

One line says whether anything needs attention. Below it are the largest sync error, the dropouts, and how much
processor time and memory the daemon uses, and [noise reduction](../sound/clean-live-input.md) while an input uses it.
Then comes a row for each output:

| In a row | What it is |
|---|---|
| Latency | From the daemon to your ears, as the output reports it. For a stereo zone, how far behind the room it is |
| Sync error | How far the output is from the shared clock while something plays. Under 5 ms is fine |
| Dropouts | Times the output ran out of sound since it was opened |
| Status | In sync, out of sync, not found, not connected, silent. **Fix** opens Room. Also the [battery](../speakers/battery.md), where the speaker reports it |
| Details | Where the latency comes from, the format, clock drift, dropped samples, device errors |

"—" means that nothing was measured. Network speakers have no sync error: they follow the daemon's clock by themselves and
don't report how close they are.

**Save a diagnostics report** puts a file in your downloads that helps with a bug report. It has your outputs and their
counters, the layout and the wiring, with the names you gave them. It has no code, file names, music folders or place of
the setup file.

## Settings

| Section | What it holds |
|---|---|
| Daemons | The computers this device can control, and **Add a daemon** |
| Phones and other computers | Whether other devices can control this daemon and, if so, the code they need, also as a QR code for the [Android app](../android/index.md). **New code** signs all of them out |
| Theme | Light, Dark or System |
| Outputs and inputs | The output your speakers share unless you wire them one by one, and the inputs that were found |
| Auracast broadcast | A [broadcast](../speakers/auracast.md) to many speakers and earbuds. Only there if the daemon was built with it |
| Sendspin players | The [Sendspin](../speakers/sendspin.md) speakers that were found, and pairing them. Only there while the daemon plays to Sendspin |
| Play from a phone | The [receivers](../listen/receivers.md): on or off, the name that apps show, the port, and who wins when two play. For Sendspin, also pairing. The address of a Snapcast server is set with [`audio-ninja receivers`](../listen/music-servers.md#snapcast) |
| Music library | The [folders](../listen/music-library.md) on the daemon's computer, whether other devices may send files, when sent files are deleted and how much space they may take |
| Saved setup | Where the daemon keeps your setup, and **Set up the speakers again** |
| Updates | Whether [a newer version](update.md) is out and how to get it, **Check now**, and the switch for the daily check |
| About | The daemon's version, and in the Android app the licences of what is inside |

While a receiver is on, any device on your network can play to it and change the volume, without the code.

### Controlling another computer

See [Connect the desktop app](phone-and-other-computers.md#connect-the-desktop-app). In a browser, open the other
computer's address instead.

## The first setup

It opens by itself while the daemon has no speakers, or when this device has never reached a daemon. **Skip setup** closes
it for good on this device, and **Settings → Set up the speakers again** opens it again.

| Step | What it does |
|---|---|
| Connect | Goes on by itself as soon as a daemon on this computer answers. For another computer, type its address and [code](phone-and-other-computers.md) |
| Speakers | You pick an output, and the app suggests a layout with no more speakers than the output has, as far as the system tells. **Choose another layout** lists all that its channels are enough for. Network speakers count as one output together. This replaces the layout and wiring in use, but no saved layout |
| Hear it | Plays a tone on each speaker. If the app wired them to channels itself, you can swap two there. Otherwise swap the cables, or change the channel in Room |
| Play something | Goes on to Sources |
