---
title: Measure where speakers stand
---

Which speaker plays a sound depends on where your [layout](saved-layouts.md) has it. Calibration can find out where your
speakers really stand, so that you don't have to measure angles by hand. It only suggests: your layout stays as it is
until you say so, and you can go back.

:::caution[Status: tested in simulation only]
In calculated rooms with echoes, distances came within 2 cm and directions within 5°. Nobody has tried it in a real room
yet, where furniture, a slanted tape and the speakers themselves add to that.
:::

![The part "Where your speakers stand" in the Calibrate view: one distance from a tape, three places for the microphone, a list of what was found beside what the layout says, and the room drawn with the new places.](../../../../../crates/gui/ui/e2e/screenshots/positions-desktop.png)

## What you need

- **Audio Ninja** [0.2.0-rc.2 or newer](../get-started/update.md#which-version-a-page-is-about).
- **A [calibration](calibration.md)** that has just finished. It counts as the measurement at your seat, so leave the
  microphone there. If that was [a phone](phone-microphone.md), go on in the app on the same phone.
- **A tape measure.**
- **Speakers on one wired output** of the computer that runs the daemon: two or more, three or more is better. See
  [What it can't place](#what-it-cant-place).

## In the app

After a calibration, the **Calibrate** view goes on with **Where your speakers stand**.

1. **Distances**: measure from the microphone at your seat to the front of one speaker. Choose that speaker, type the
   metres, and press **Work out the distances**. The others follow from when their sound arrived.
2. **Directions**: put the microphone 50 cm to the right of where it was, as you sit there. Use the tape, and keep it at
   the same height. Press **Measure**. Then put it 50 cm in front of your seat, and measure again.
3. **Look at what was found.** Each speaker has its new place, and under it the one that your layout has now. The
   drawing shows your room with the new places. Untick a speaker to leave it where it is, or **Use the directions** to
   take only the distances.
4. Press **Move the speakers**. **Put them back** undoes it, until you change the layout yourself.

If your layout is a saved one, the saved one changes too. The wiring and the corrections stay as they are.

## From the command line

```bash
audio-ninja calibration start          # the microphone is at your seat
audio-ninja positions distance FL 1.72 # by tape, to the front left speaker
audio-ninja positions measure right    # move it 50 cm to the right first
audio-ninja positions measure front    # then 50 cm in front of the seat
audio-ninja positions apply
```

After the last measurement it lists what it found. This is with the simulated microphone, whose speakers stand at −37°,
26°, 3°, −118° and 101°:

```text
Speaker  Distance  Direction    Problem
FL         1.72 m  -37° ±4°
FR         2.41 m  26° ±4°
C          3.09 m  3° ±4°
LFE             –  –            a subwoofer's sound is too low to time
SL         4.46 m  -118° ±5°
SR         5.15 m  101° ±5°
```

`audio-ninja positions show` lists it again, `apply --distances-only` leaves the directions alone, and
`audio-ninja positions undo` goes back.

## What it can't place

Every speaker that it can't place stays where it is in your layout, and the list says why.

- **Subwoofers**: their sound is too low to say when it arrives.
- **Network and Bluetooth speakers, and phones**: they add a delay of their own that changes from one time to the
  next. A microphone can't tell that from distance.
- **Speakers on a second output**: two outputs never start at quite the same time. The output with the most speakers is
  measured.
- **Heights**: it takes them from your layout. For speakers above you, set the height first.

[How calibration works](how-calibration-works.md#where-speakers-stand) has the reasons.

## If something is wrong

- **"No directions yet. Left and right came out the wrong way round"** → the microphone was to the left of your seat, or
  two speakers are swapped → press **Test** in the **Room** view to hear which speaker is which, and measure again.
- **"The measurements don't agree"** → the microphone was not 50 cm away, stood higher or lower, or something was in its
  way → measure both places again.
- **"The microphone heard the same as at the seat"** → it wasn't moved → move it, and measure again.
- **A distance is plainly wrong** → some active speakers take a few milliseconds to work on the sound, which looks like
  1 m or more → untick that speaker, or use only the directions.
- **All directions are turned by the same angle** → you weren't facing the front when you put the microphone "in
  front" → measure both places again, along the line to the middle of your front speakers.
- **The list is empty but for reasons** → the calibration left speakers out, or they play over the network → calibrate
  with all speakers that are wired to one output.
