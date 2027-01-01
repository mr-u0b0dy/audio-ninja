---
title: Calibrate your room
---

Calibration measures each speaker with a microphone at your seat. Then every speaker is heard at the same moment and
equally loud, and the bass peaks that the room adds are turned down.

:::caution[Status: tested in simulation only]
Tested with calculated rooms, noises and microphones. Nobody has calibrated a real room and reported it yet.
:::

![The Calibrate view, step 1 of 4: a choice of microphone, a list of the speakers to measure, and Start measuring.](../../../../../crates/gui/ui/e2e/screenshots/calibrate-desktop.png)

## What you need

- **A [layout](preset-layouts.mdx)** with your speakers. You don't have to [wire them](../speakers/wired.md) yourself.
- **A microphone** on the computer that runs the daemon, or [your Android phone](phone-microphone.md). Any microphone
  measures delays and levels. For the EQ, take a measurement microphone. It has to record at the rate that the outputs
  play at, usually 48 kHz.
- **A quiet room.** Calibration measures the noise and copes with some of it: see [Noisy rooms](#noisy-rooms).
- About a minute and a half for a 5.1 room.

:::caution[It is loud]
A rising tone plays from each speaker, and the volume setting doesn't change it. Turn your amplifier to where you usually
have it, or lower.
:::

## In the app

Put the microphone at your seat, at ear height, pointing up. Pause the music, and open **Calibrate**.

1. **Microphone**: choose it, or leave the computer's usual input. Untick speakers that you don't want to measure: they
   keep their delay and level, so they may not line up with the rest.
2. Press **Start measuring** and keep quiet. The app names the speaker that plays. The first one plays once more at the
   end. **Cancel** stops at once and changes nothing.
3. **Review** the delay, level and EQ of each speaker. Press one to see its response: dashed as measured, solid with the
   EQ. Warnings stand at the top.
4. Press **Apply**.

If the speakers were wired automatically, Apply writes that wiring down and adds the corrections to it. **Room → Wire
automatically** goes back, and forgets them.

## From the command line

```bash
audio-ninja calibration start     # measures, and shows the result
audio-ninja calibration apply     # uses it
```

`start` waits until all speakers are measured. This is its answer with a simulated microphone, which hears each speaker
a little later and quieter than the one before:

```text
Speaker      Delay      Trim     SNR  EQ
FL        10.00 ms   -9.7 dB       –  none
FR         8.00 ms   -7.8 dB       –  none
C          6.00 ms   -5.8 dB       –  none
LFE        4.00 ms   -3.9 dB       –  none
SL         2.00 ms   -1.9 dB       –  none
SR         0.00 ms    0.0 dB   64 dB  none
Clock drift between microphone and outputs: 0.0 ppm
Run `audio-ninja calibration apply` to use these corrections.
```

In a real room, the EQ column lists what is cut, such as `60 Hz -7.5 dB Q4.3`. SNR is how far the tone stands above the
noise.

You can choose the microphone and the tone:

```bash
audio-ninja input list
audio-ninja calibration start --input "UMIK-1" --speakers FL,FR,C
audio-ninja calibration start --sweep-seconds 6 --level-db -20     # longer and quieter
audio-ninja calibration start --repeats 1                          # quicker, but a sudden noise goes unnoticed
```

`audio-ninja calibration status` shows the result again, and `audio-ninja calibration cancel` stops a measurement.
<kbd>Ctrl</kbd>+<kbd>C</kbd> does too.

## Check it worked

In the app, **Room correction** in the **Sound** view says "On", and for how many speakers. On the command line,
`audio-ninja routing show` lists the trim and delay of each speaker.

Then listen to a voice in stereo. It should come from the middle between the front speakers.

## Noisy rooms

Calibration listens to the room before each speaker plays.

- **Steady noise**, such as a fan or traffic: each speaker plays the tone three times, and the average has less noise.
- **A sudden noise**, such as a door: the tone that it spoiled is left out, and the result says so.
- **Too much noise**: the measurement stops, says where the noise is, and changes nothing. Switch the noise off and
  measure again.

If you can't switch it off, the app may offer **Measure … dB louder**. On the command line, the answer names a level to
try, such as `--level-db -6`. It never gets louder by itself. Mind your ears and your speakers: 6 dB is four times the
power.

## Find out where your speakers stand

Leave the microphone where it is, take a tape measure, and go on with
[Measure where speakers stand](measured-positions.md).

## Export to CamillaDSP

If [CamillaDSP](https://github.com/HEnquist/camilladsp) plays your speakers, it can do the correction instead. Press
**Export for CamillaDSP**, or:

```bash
audio-ninja calibration export -o room.yml
```

The file has the level, delay and EQ of each speaker on one output. It reads from the standard input and writes to the
standard output: put your own devices there before you use it. It is written after CamillaDSP's documentation and has not
been tried with the program.

## If something is wrong

- **"Set a speaker layout before calibrating"** → there is nothing to measure yet → [choose one](preset-layouts.mdx).
- **"The input records at 44100 Hz, the outputs play at 48000 Hz"** → the microphone runs at another rate → change its
  rate in the computer's sound settings.
- **"Speaker … is barely above the noise"** → it is off or not connected, or something loud is running → check the
  speaker with **Test** in the **Room** view, and measure again.
- **"A calibration is running"** → the layout, the wiring, the zones and the output can't change while it measures → wait,
  or run `audio-ninja calibration cancel`.
- **"Too noisy below 200 Hz"** → a fan, a fridge or traffic → switch it off, or measure louder.
- **"Noises came and went"** → the tones of a speaker differ too much to tell which are right → measure again when it is
  quiet.
- **"The first speaker measured … louder the second time"** or **"sounded different at the end"** → something made noise
  or the microphone moved → measure again.
- **A speaker is silent after Apply** → the output had no channel for it, and the others used to play its part →
  [wire it](../speakers/wired.md) to an output of its own.

## How it works

[How calibration works](how-calibration-works.md) says what is measured, and what isn't.
