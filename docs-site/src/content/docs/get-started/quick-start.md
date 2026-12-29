---
title: Quick start
---

From a fresh [install](install.md) to the first sound, on the computer your speakers are connected to.

:::caution[Status: tested in simulation only]
Followed on a fresh Ubuntu 24.04 with a virtual sound output, not with real speakers. Turn your amplifier down before
you start.
:::

## 1. Start the daemon

In a terminal:

```bash
audio-ninja-daemon
```

When it is ready, it says:

```text
… Listening on http://127.0.0.1:8080
… Open the app in a browser: http://127.0.0.1:8080/
```

If a line that starts with `Error:` follows, it has stopped: see [If you hear nothing](#if-you-hear-nothing). On Linux,
lines about `ALSA lib` or `jack server` are harmless.

Leave the terminal open: the daemon runs until you close it or press Ctrl+C.

## 2. Open the app

Open `http://localhost:8080` in a browser on the same computer. The first time, the app helps you set up.

### Choose your speakers

The app asks **Where should the sound come out?**

1. Select the output your speakers are connected to. On Linux it is often called "default".
2. Look at the blue button. If it doesn't name the speakers you have, press **Choose another layout** and pick yours in
   the **Layout** list. For two speakers that is **Stereo, 2 speakers**, near the top.
3. Press the blue button, such as **Continue with Stereo**.

The app goes by how many channels an output says it has. On Linux that is often many more than there are speakers, so
it may offer 5.1 for a stereo pair.

### Hear each speaker

The app asks **Does the sound come from the right place?** Press **Test** beside a speaker: a tone plays on that one
only, until you press **Stop**. Turn your amplifier up slowly until you hear it well: Audio Ninja's own volume doesn't
change the tone.

If a tone comes from the wrong speaker, choose where it should play in the list beside its name. If there is no list,
swap the cables, or change the channel later in **Room**. Then press **Continue**.

:::note[5.1 on Linux: expect to swap]
Linux can have the channels in another order than Audio Ninja. With a virtual 5.1 output, **Centre** came out of the left
surround and **Subwoofer** out of the right one, and the other way round. Two swaps put it right: let **Centre** play on
channel 5, and **Subwoofer** on channel 6.
:::

## 3. Play something

1. Press **Open Sources**.
2. Draw the **Volume** at the bottom down to about −20 dB. It starts at 0 dB, which is as loud as it gets.
3. Press **Open file**, at the top right, and pick a music file. It plays at once.
4. Draw the volume up until it is right.

## Check it worked

You hear the file. Open **Now playing**: the plan of your room lights up around each speaker that plays, and more when
it is louder.

## If you hear nothing

- **The plan lights up, but the speakers are silent** → the sound goes to another output → choose the right one under
  **Settings → Outputs and inputs**.
- **The app only offers "Test output, no sound"** → the daemon found no sound card → connect one, check that other
  programs can use it, and start the daemon again.
- **The page doesn't open** → the daemon isn't running → look in its terminal for a line that starts
  with `Error:`.
- **`Address already in use` in the terminal** → another program uses port 8080, maybe another daemon → stop it, or start
  the daemon with `--port 8090` and open `http://localhost:8090`.
- **You see the app, but not the questions** → this daemon has speakers already → open **Settings → Saved setup** and
  press **Set up the speakers again**.

## Next

- [Control it from your phone](phone-and-other-computers.md)
- [Place your speakers where they really stand](the-app.md#the-layout-editor)
- [Play your music folders](../listen/music-library.md) or [internet radio](../listen/streams-and-queue.md)
- [Add more speakers](../speakers/index.md)
