---
title: Quick start
---

From a fresh build to a playing file. [Install](install.md) comes first.

:::caution[Status: tested in simulation only]
These steps were tried with an output that makes no sound, not with real speakers. Turn your amplifier down before you
play the first file.
:::

## 1. Start the daemon

```bash
audio-ninja-daemon
```

Leave it running. It says where to find the app:

```text
Listening on http://127.0.0.1:8080
Open the app in a browser: http://127.0.0.1:8080/
```

## 2. Open the app

On the same computer, open `http://localhost:8080` in a browser. The first time, the app
[helps you set up](the-app.md#the-first-setup): choose the output your speakers are connected to and a layout, and
play a tone on each speaker.

## 3. Play something

Open **Sources** and click **Open file**, or drop a file on the page. The room plan on **Now playing** lights up where the
sound is.

## Or without the app

In a second terminal:

```bash
audio-ninja sinks list                       # the outputs; * marks the one in use
audio-ninja layout set stereo
audio-ninja volume -20                       # start quietly
audio-ninja transport load-file ~/Music/song.flac
audio-ninja transport play
```

## Check it worked

```bash
audio-ninja levels
```

shows a moving level for each speaker while the file plays:

```text
        peak dB   rms dB
FL        -12.2    -15.3  [########################      ]
FR        -12.2    -15.3  [########################      ]
```

## If you hear nothing

- **`levels` shows sound, but the speakers are silent** → the sound goes to another output → choose the right one with
  `audio-ninja sinks default <sink>`, or in the app under **Settings → Outputs and inputs**.
- **`sinks list` shows only `null`** → the daemon found no sound card → connect one, check that other programs can use
  it, and start the daemon again.
- **"Address already in use" when the daemon starts** → another program uses port 8080, maybe another daemon → stop
  it, or start the daemon with `--port 8090` and open that port in the browser.

## Next

- [Use it from your phone](the-app.md#open-it)
- [Choose or change your layout](../room/preset-layouts.mdx)
- [Play your music folders](../listen/music-library.md) or [internet radio](../listen/streams-and-queue.md)
- [Add more speakers](../speakers/index.md)
