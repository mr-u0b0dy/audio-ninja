---
title: Room Calibration
---

Calibration measures every speaker with a microphone at your listening position and corrects
three things:

- **Timing**: each speaker is delayed so its sound arrives together with the farthest one.
- **Level**: each speaker is turned down to match the quietest one. Calibration never boosts.
- **Room peaks**: parametric EQ cuts the bass peaks the room adds (20–500 Hz, or 20–150 Hz for
  the LFE). Dips are left alone, because boosting a room null wastes amplifier power and doesn't
  fill it.

The corrections are written into the [routes](../api/reference.md#sinks--routing), so they apply to
everything the engine plays. You can also export them as a CamillaDSP configuration.

## What you need

- A microphone the computer can record from. A measurement microphone (UMIK-1, EMM-6 or
  similar) gives the most accurate EQ. Any microphone measures timing and level well.
- The microphone must record at the rate the outputs play at, usually 48 kHz.
- A speaker layout. Routes are optional: with auto routing, applying the result creates routes
  for you.
- A room that is reasonably quiet. Calibration measures the noise and copes with some, or says that
  there is too much: see [Noisy rooms](#noisy-rooms).

## How it works

1. For each speaker in turn, calibration listens to the room for 2 seconds, then plays a
   20 Hz–20 kHz logarithmic sweep 3 times, each followed by a second of silence. Finally the first
   speaker plays once more. One recording covers the whole sequence.
2. The routes' current trim, delay and EQ are bypassed while measuring, so the bare speakers are
   measured.
3. Dividing the recording's spectrum by the sweep's gives each speaker's impulse response. Its
   peak gives the arrival time to a fraction of a sample. The level comes from 500 Hz–2 kHz, or
   from 40–100 Hz for the LFE.
4. Every sweep starts at a known point in the output stream, so the arrival differences don't
   depend on when recording started. The repeated sweeps, and the first speaker's last one, show
   whether the microphone's clock runs faster or slower than the outputs' clock (common with USB
   microphones), and that drift is removed.
5. Room peaks are found on a 1/6-octave smoothed response, and cut one band at a time, up to 5
   bands and at most 12 dB each.

Each subwoofer is measured too, and its trim and delay are its level and delay in
[bass management](bass-management.md). The sweeps go to the bare speakers, without crossovers.

A full 5.1 measurement with the default three 3-second sweeps takes about a minute and a half. With
one sweep per speaker it takes about 40 seconds.

## Noisy rooms

- **Steady noise** (a fan, a fridge, traffic): the noise recorded before each speaker shows how far it
  would move the measured response. The sweeps of a speaker are averaged, which lowers steady noise by
  5 dB with three of them.
- **Sudden noise** (a door, a cough): the sweeps of a speaker are compared with each other. One that
  differs from the others is left out, and the result says so. This needs at least three sweeps: with
  two, nothing tells which one is right, and with one it goes unnoticed.
- **Too much noise**: the speaker has to stand 15 dB above the noise at all frequencies the corrections
  use (20 Hz–2 kHz, or 20–200 Hz for a subwoofer), which keeps the reading within about 1.5 dB. If
  it doesn't, calibration stops after that speaker and says where the noise is, such as "Too noisy
  below 200 Hz. Is a fan or dishwasher running?". Nothing is changed.

Switch the noise off and measure again, or **measure louder**: the app offers up to 6 dB more, never above
−3 dBFS (the highest sweep level there is) and never so loud that the microphone would overload. It
doesn't get louder by itself. Mind your ears and your speakers: 6 dB is four times the power.

These checks were tested in simulation only, with computed rooms and noises.

## In the app

Open **Calibrate**:

1. Choose the microphone, or leave the computer's usual input. It has to be plugged into the
   daemon's computer. Untick speakers you don't want to measure; they keep their delay and level,
   so they may not line up with the rest. **Tone length, level and repeats** has the settings of the
   sweep. Pause the music first.
2. Press **Start measuring** and keep quiet. The view names the speaker that plays; the first one
   plays again at the end. The **Microphone** meter shows what the microphone hears, with a mark at
   the noise of the room. **Cancel** stops at once and changes nothing. If the room is too noisy, the
   run stops with the reason and, where it can help, **Measure louder**.
3. Review the delay, level and EQ of each speaker. Press one to see its frequency response: dashed
   as measured, solid with the EQ. Warnings stand on top.
4. Press **Apply**. **Export for CamillaDSP** saves the same corrections as a file.

If the speakers were wired automatically, Apply writes the wiring down as it is and adds the
corrections. **Room → Wire automatically** goes back, and forgets them.

## From the command line

```bash
# Measure every speaker in the layout and wait for the result
audio-ninja calibration start

# Choose the microphone (an id from `audio-ninja input list`, or its name),
# measure only some speakers, use longer, quieter sweeps
audio-ninja calibration start --input input_1 --speakers FL,FR,C --sweep-seconds 6 --level-db -20

# One sweep of each speaker: quicker, but a sudden noise goes unnoticed
audio-ninja calibration start --repeats 1

audio-ninja calibration status      # the table again (--json for the raw result)
audio-ninja calibration apply       # write the corrections into the routes
audio-ninja calibration export -o room.yml   # CamillaDSP configuration
audio-ninja calibration cancel
```

`start` waits and prints, for example:

```text
Speaker      Delay      Trim     SNR  EQ
FL         2.50 ms   -3.0 dB   58 dB  60 Hz -7.5 dB Q4.3
FR         0.00 ms    0.0 dB   61 dB  none
C          3.50 ms   -1.5 dB   55 dB  none
Clock drift between microphone and outputs: 0.4 ppm
Run `audio-ninja calibration apply` to use these corrections.
```

Press <kbd>Ctrl</kbd>+<kbd>C</kbd> to cancel while it runs.

The REST endpoints are described in the [API reference](../api/reference.md#calibration).

## Export to CamillaDSP

`calibration export` (or `GET /calibration/export`) writes the following for each speaker on
one output:

- a `Biquad` `Peaking` filter per EQ band
- a `Gain` filter for the trim
- a `Delay` filter in milliseconds with subsample precision

The syntax follows the CamillaDSP 3 and 4 documentation. The capture and playback devices are
placeholders (stdin and stdout): set them to your own devices before running it.

## Tips and limits

- **A speaker is "barely above the noise"**: check that it is on and connected, then raise
  `--level-db` or the amplifier, or use longer sweeps.
- **"The first speaker measured louder the second time"** or **"sounded different at the end"**:
  something made noise, or the microphone moved, during the run. Measure again.
- **"Noises came and went"**: the sweeps of a speaker differ too much to tell which are right, or
  something was switched on after the room was heard. Measure again when it is quiet.
- **Delays are relative.** The farthest speaker gets 0 ms. Network speakers (Snapcast) have
  their own buffering; the measurement includes it, so the delays already compensate for it.
- **Automatic wiring.** `apply` writes down the wiring that plays now, with every speaker on the
  channel it was measured on, and adds the corrections. Speakers the output has no channel for get
  no route: they stay silent, and the others stop playing their part.
- **Calibrated a 7.1 layout from the command line before this was fixed?** `apply` and `export`
  could swap the sides and backs. If you hadn't wired the speakers yourself, run
  `audio-ninja routing auto`, then calibrate and apply again.
- **One listening position.** Averaging several microphone positions, target curves, and
  subwoofer crossover or phase tuning are not built yet.
- The engine runs the PEQ as biquads in the router: about 5 multiplications per band per sample.
