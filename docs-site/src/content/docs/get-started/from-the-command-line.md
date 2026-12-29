---
title: Set it up from the command line
---

The same as the [quick start](quick-start.md), without a browser: for a computer without a screen, or if you like
terminals better.

:::caution[Status: tested in simulation only]
These commands were run with a virtual sound output, not with real speakers. Turn your amplifier down before you start.
:::

## What you need

- Audio Ninja [installed](install.md)
- The daemon running: `audio-ninja-daemon`, in a terminal of its own

## Set it up

1. List the outputs:

   ```bash
   audio-ninja sinks list
   ```

   `*` marks the one that plays:

   ```text
       sink                                     channels  kind
       null                                            2  null
       null:8                                          8  null
   *   cpal:default                                   32  local_device
       cpal:pulse                                     32  local_device

   * default sink   > open now
   ```

   To use another one, give its name as it is there:

   ```bash
   audio-ninja sinks default cpal:pulse
   ```

2. Say which speakers you have. `audio-ninja layout presets` lists the names:

   ```bash
   audio-ninja layout set stereo
   ```

   On Linux, an output with more than two speakers also needs
   [its channels wired](../speakers/wired.md#if-you-want-to-choose-the-channels). The app does that by itself in its
   first setup. Check each one with a tone: Linux may have them in
   [another order](quick-start.md#hear-each-speaker).

3. Hear each speaker. The tone plays on this one only, until you play it on another. Only your amplifier changes how loud
   it is:

   ```bash
   audio-ninja routing tone FL
   ```

   Do the same with `FR`, and with the other speakers if you have more. Then stop it:

   ```bash
   audio-ninja routing tone-off
   ```

4. Play a file, quietly at first: −20 dB, where 0 is full. Give the full path of one of yours:

   ```bash
   audio-ninja volume -20
   audio-ninja transport load-file ~/Music/song.flac
   audio-ninja transport play
   ```

The daemon saves the outputs, the layout and the volume, and has them again after a restart.

## Check it worked

```bash
audio-ninja levels
```

It shows the level of each speaker at this moment:

```text
        peak dB   rms dB
FL        -44.1    -47.0  [########                      ]
FR        -44.1    -47.1  [########                      ]
```

## If something is wrong

- **`levels` shows sound, but you hear nothing** → the sound goes to another output → choose another one in step 1.
- **`sinks list` shows only `null` outputs** → the daemon found no sound card → connect one, check that other programs
  can use it, and start the daemon again.
- **`Connection refused`** → the daemon isn't running → start it.

## Next

- [Control it from your phone](phone-and-other-computers.md)
- [Every command](../reference/command-line.md)
