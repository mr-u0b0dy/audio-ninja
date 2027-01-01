---
title: Add a Bluetooth speaker
---

A Bluetooth speaker that is paired with the daemon's computer can play in two ways:

- **As a stereo zone**, unless you choose otherwise: a [stereo mix](stereo-zones.md) of everything, about 0.2 seconds
  behind the room.
- **As one speaker** of your layout, such as the rear left. Everything else then waits for it.

:::caution[Status: tested in simulation only]
Tested with simulated outputs and, on Linux, with an emulated speaker. No real Bluetooth speaker has been tried yet, so
expect to adjust the delay by ear.
:::

## What you need

- A Bluetooth speaker, paired and connected in your system's own Bluetooth settings. Audio Ninja has no Bluetooth of
  its own: it plays to the output your system offers
- The daemon on that computer. On Linux, each speaker is an output of its own only in a version
  [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about)

## Make sure it is recognised

```bash
audio-ninja sinks list
```

A recognised speaker has the kind `bluetooth (Stereo zone)`. What you see depends on the system:

| System | What Audio Ninja sees |
|---|---|
| macOS, Windows | Each Bluetooth speaker by its name |
| Linux with PipeWire or PulseAudio | Each Bluetooth speaker by its name, as `bluetooth:` and its address |
| Linux with BlueALSA | Outputs whose names have `bluealsa` in them |

If it says `bluetooth LE Audio`, the system uses the [newer kind of Bluetooth sound](le-audio.md).

On Linux there are also the outputs `default`, `pipewire` and `pulse`. They play on whatever output the system uses,
which can be a Bluetooth speaker too. If you use one of them for that, say so:

```bash
audio-ninja sinks use "cpal:pipewire" --bluetooth yes
```

`--bluetooth no` says that it isn't, and `--bluetooth auto` goes back to what the system says.

## As a stereo zone

In the app, open **Room** and turn it on under **Stereo zones**.

That is all. It is fine in another room; in the same one you hear it as an echo.

## As one speaker

In the app:

1. Open **Room** and press what the speaker of your layout plays on.
2. Choose the Bluetooth speaker.
3. Tick **Use it as one speaker** and press **Save wiring**.

On the command line, the first command asks whether you are sure:

```bash
audio-ninja sinks use "cpal:JBL Flip 5" one-speaker
audio-ninja routing set FL=cpal:HDMI@0 FR=cpal:HDMI@1 "SL=cpal:JBL Flip 5@0"
```

`routing set` replaces the whole wiring, so list every speaker.

What to know before you do:

- **Everything waits for it.** All other outputs play about 0.2 seconds later. Play, seek and volume take that much
  longer to be heard, and a TV on a live input is behind its picture.
- **It can wander.** The radio link stores sound as it likes and doesn't say how much. Audio Ninja follows what the
  device reports, and nothing after that.
- **It plays that one channel only**, on both sides if it is a stereo speaker.
- **It leaves the stereo zones.**

To go back, wire that speaker of your layout to something else in the app. On the command line, change the wiring
first, and then:

```bash
audio-ninja sinks use "cpal:JBL Flip 5" auto
```

It can then be a stereo zone again. Turn that on under **Stereo zones**.

## Set the delay

Few systems say how late a Bluetooth speaker really is. Audio Ninja believes the device if it reports 100 ms or more,
and assumes 200 ms otherwise. For [LE Audio](le-audio.md#the-delay) it is 50 ms or more, and 100 ms otherwise. If the
speaker is ahead of the others or behind them, change **Bluetooth delay** in its wiring, or:

```bash
audio-ninja sinks use "cpal:JBL Flip 5" --latency 240
```

- 0 to 350 ms, or `auto` to leave it to Audio Ninja again.
- A larger number moves the Bluetooth speaker earlier, compared with the others.
- As one speaker, it can be measured too: [calibration](../room/calibration.md) sets the difference that is left.

## Check it worked

While music plays, `audio-ninja sinks list` marks the speaker with `>`. As one speaker, it also says how long the
others wait:

```text
Everything plays 200 ms later to stay in time with a Bluetooth speaker.
```

**Health** in the app shows the same, and how far the speaker is from the others, as far as it reports. If your system
knows [how full its battery is](battery.md), you see that too.

## When it is switched off

On Linux with PipeWire or PulseAudio, a speaker that is switched off or out of reach falls silent, and the others play
on. It plays again by itself when it is connected again. Its sound never moves to another output.

## If something is wrong

- **It isn't in the list on Linux** → the daemon can't reach PipeWire or PulseAudio → it has to run as the user who is
  logged in, not as a [system service](../get-started/background-service.md).
- **"it cannot be both SL and SR"** → one Bluetooth speaker is wired to two speakers of the layout → wire one of them
  to something else.
- **"… is a Bluetooth output and plays a stereo mix of everything"** → it isn't used as one speaker yet → run the
  `one-speaker` command first.
- **"SL is wired to …: wire that to something else first"** → it is still one speaker of the layout → change the
  wiring first.
- **"add --yes to use it as one speaker"** → the command runs in a script and can't ask → add `--yes`.
