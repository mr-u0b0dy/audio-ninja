---
title: Measure how well your speakers are in time
---

Play a track of clicks, record it where you sit, and see how far apart the speakers are in milliseconds. This only
measures. To set the delays as well, use [calibration](../room/calibration.md).

:::caution[Status: tested in simulation only]
Tested with computed recordings and with the click track played through the daemon into a stream, not in a room.
:::

## What you need

- The `audio-ninja` command line. Measuring works without the daemon
- A microphone where you sit, and a program that records it to a WAV file
- The number of channels of your layout. For 5.1 that is 6

## 1. Make the click track

```bash
audio-ninja measure-sync generate clicks.wav --channels 6
```

Each channel clicks in turn, half a second apart, eight times over. For six channels that takes 30 seconds.

## 2. Record it

1. Turn all [stereo zones](stereo-zones.md) in earshot off. Otherwise the microphone hears each click twice.
2. **Start recording first.**
3. Play the track:

   ```bash
   audio-ninja transport load-file "$PWD/clicks.wav"
   audio-ninja transport play
   ```

4. When it is over, save the recording as `recording.wav`.

## 3. Read the result

Give the same number of channels:

```bash
audio-ninja measure-sync analyze recording.wav --channels 6
```

```text
Found 40 of 48 clicks

channel  offset (ms)  spread (ms)  rounds
      0       +0.000       0.000       8
      1       +1.250       0.000       8
      2       +3.500       0.000       8
      3    not heard           -       0
      4       +2.104       0.000       8
      5       +2.146       0.000       8
```

- **Channel** follows the order in the file: front left, front right, centre, LFE, side left, side right. In a track
  with 8 channels, 4 and 5 are the rears, and 6 and 7 the sides.
- **Offset** is how much later than channel 0 it is heard. Sound takes about 2.9 ms for each metre, so a speaker that
  is a metre further away shows 2.9 ms although it is in time. Put the microphone equally far from all speakers to see
  the timing alone.
- **Spread** is how much the offset changed between the eight rounds. A large one means that the speaker wanders.

## What to do about an offset

Run [calibration](../room/calibration.md), or set a speaker's **Delay** in the app under **Room**. Delay the speakers
that are heard first. The most is 500 ms.

## If something is wrong

- **A channel is "not heard"** → its speaker is silent, too quiet, or a subwoofer, which can hardly play a click →
  test the speaker with a tone. You can ignore it for the LFE.
- **Clicks are missing, or the wrong channels are "not heard"** → the recording started after the track, or the number
  of channels differs from the track's → start recording first, and give the same options to both commands.
- **"File not found"** when you load the track → the daemon looks in its own folder → give the whole path, as above.
- **Offsets near 250 ms make no sense** → a speaker is off by more than half the time between two clicks → make the
  track with a larger `--spacing-ms`, such as 2000, and give the same to `analyze`.
- **The recording has several channels** → only the first is analysed → choose another with `--input-channel 1`.

`--json` prints the result for other programs.
