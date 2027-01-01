---
title: How calibration works
---

Each speaker plays a rising tone, and a microphone at your seat records it. From the recording, Audio Ninja works out when
the sound arrived, how loud it was, and where the room makes the bass louder. It corrects these by waiting, turning down
and cutting. It never makes anything louder. [Calibrate your room](calibration.md) has the steps.

:::caution[Status: tested in simulation only]
The numbers on this page come from the design and from tests with calculated rooms. No real room has been measured yet.
:::

## What it corrects

- **Timing**: every speaker waits for the one whose sound arrives last, which is usually the farthest. That one gets
  0 ms.
- **Level**: every speaker is turned down to the quietest one. Speakers are compared between 500 and 2000 Hz, subwoofers
  between 40 and 100 Hz.
- **Peaks**: a room makes some bass notes much louder than others. Peaks of 3 dB or more between 20 and 500 Hz are cut
  (150 Hz for a subwoofer): at most five for each speaker, and none by more than 12 dB.

Dips are left alone. In a dip, the sound cancels itself out at your seat, and playing louder makes both parts louder: it
costs power and fills nothing.

The corrections become part of each speaker's wiring, so they apply to everything that plays in the room. Headphones and
stereo zones don't get them.

## What it plays

1. **Two seconds of quiet**, to hear the noise of the room.
2. **A tone that rises from 20 Hz to 20 kHz in 3 seconds**, three times, with a second of silence after each for the room
   to die down.
3. The same for the next speaker, and so on.
4. **The first speaker once more.**

Everything is one long recording. Corrections that are already in use are left out while it measures, and so are the
[crossovers](how-bass-works.md): it hears the bare speakers.

## How it gets from there to numbers

Dividing the recording by the tone that was played gives each speaker's *impulse response*: what a very short click from
it would sound like at your seat. The highest point is when the sound arrives, to a fraction of a sample. The rest gives
the level and the peaks.

Nobody knows exactly when the recording began, but that doesn't matter. Each tone starts at a known place in what is
played, and only the differences between speakers count. The delay of a network speaker is measured along with its
distance, so it is corrected too.

The clock of a USB microphone runs a little faster or slower than that of the outputs. The repeated tones show by how
much, and it is taken out. The first speaker plays again at the end to show whether anything moved.

## With a phone

[A phone](phone-microphone.md) has its own clock, and sends what it records over Wi-Fi, which is late by a different
amount every moment. Neither matters. The phone counts its samples where it records them, so the recording is the same
whenever it arrives, and its clock is treated like that of a USB microphone. Only a missing piece would do harm: every
speaker after it would seem closer. So the phone also sends the time of each part. If that runs away from the count, the
measurement stops and says so.

Android has a source for recordings that leaves the sound alone (`UNPROCESSED`). On a phone without it, the one for
speech recognition is used, where automatic levels and noise suppression have to be off too. If the phone says how its
microphone hears, that is taken out of each speaker's response before the level and the EQ are worked out, by at most
20 dB.

## Noise

- **Averaging three tones** lowers steady noise by 5 dB.
- **The tones of a speaker are compared with each other**, and one that differs from the others is left out. This needs
  three tones or more: with two, nothing says which one is right.
- **A speaker has to stand 15 dB above the noise** at every frequency that the corrections use: up to 2 kHz, or 200 Hz for
  a subwoofer. The result is then right to about 1.5 dB. If it doesn't, the measurement stops after that speaker.

A louder try goes up by at most 6 dB, never above −3 dBFS, and never so far that the microphone would overload.

## Where speakers stand

[Measuring positions](measured-positions.md) uses the same recording for something else. For that, the first sound
counts and not the loudest: an echo can be louder than the speaker itself.

- **Distance.** The recording says that one speaker's sound came 2 ms after another's, so it stands 69 cm farther
  away. It doesn't say how far away either of them is, because nobody knows how long the output and the microphone
  take. One distance from a tape settles that for all.
- **Direction.** With the microphone 50 cm to the right, a speaker on the right is heard up to 1.5 ms earlier, and one
  on the left as much later. A second place in front of the seat does the same for front and back. Each recording has
  an unknown delay of its own, so the speakers are compared with each other, and the directions are the ones that fit
  both recordings best. The microphone may stand a few centimetres off: that is part of the sum.
- **How sure it is.** The "±" beside a direction is what these errors can add up to. A direction that is less sure
  than 12° isn't shown. From three speakers on there is more to go by than it takes, so a mistake shows: then there
  are no directions, but a reason.
- **In front or behind.** Two speakers sound the same at all three places whether they stand in front of you or
  behind. Your layout decides then, and the app says so.

This only works for speakers whose delays differ by nothing but distance: those of one output of this computer. A
network speaker keeps time to a fraction of a millisecond, which is plenty for listening, but 0.3 ms is already 10 cm.
While the speakers of one output are measured, the daemon also stops correcting that output against the computer's
clock, which moves the sound by such amounts.

## What it can't do

- **One seat only.** It can't average several places, so another seat can sound worse than before. For that one, you can
  [move the delays and levels](follow-the-listener.md), but not the EQ.
- **No curve to aim for.** It cuts peaks down to the speaker's own level and doesn't shape the sound any further.
- **No crossovers.** You choose which speakers are small, and [the crossover](bass-management.md).
- **No heights.** [Where speakers stand](#where-speakers-stand) has the rest.
