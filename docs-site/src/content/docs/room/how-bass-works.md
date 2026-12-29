---
title: Where the bass goes
---

The bass of small speakers and the LFE channel are added up and played by the subwoofers, or by the large front speakers
when there are none. [Set up the bass](bass-management.md) says how to choose; this page says what happens.

:::caution[Status: tested in simulation only]
The numbers on this page come from tests with calculated signals, not from a measured room.
:::

## Two kinds of bass

**The bass of a small speaker** is cut off at its crossover and goes elsewhere. The cut is a 4th-order Linkwitz-Riley
crossover, chosen because its two halves add up to the original level. In the tests the sum stays within 0.05 dB.

**The LFE channel** is a channel of its own in films and some music, for effects that need a subwoofer. It is recorded
10 dB lower than the other channels, so that it has room for loud effects, and plays 10 dB louder. This is right for a
subwoofer that is as loud as your other speakers, which is what [calibration](calibration.md) aims for.

## What plays it

- **Several subwoofers** all play the same signal, each at an equal share. Four are as loud as one when their sound
  arrives together, which is what the delays are for. Only a mix with two LFE channels, such as 22.2, plays each on the
  subwoofer that has its label, `LFE1` or `LFE2`.
- **Without a subwoofer**, the large speakers at front left and right take the bass, or the ones nearest to those places.
- **With neither**, small speakers keep their own bass, and the LFE is left out.

## What isn't changed

- **Headphones and stereo zones** get the whole sound of every channel: the crossovers are only for the speakers of the
  room. A stereo zone leaves out the LFE, as a stereo version of a film does. Headphones play it without the 10 dB.
- **The test tone and calibration** go to the bare speaker.
- **Without a layout**, the channels go out as they are.
- **With [Headphones mode](../sound/headphones.md) on**, the room plays the headphone mix, and nothing goes to the
  subwoofers.

A network speaker that asks for one channel, such as `--mode channel:LFE`, is a speaker of the room, so it does get its
share of the bass.

## Loud bass

The 10 dB, and the bass of many speakers in one place, can add up to more than digital sound can hold. Then a limiter
for the subwoofers alone turns them down for a moment, and the other speakers stay as they are. It comes after the
volume, so at normal listening levels it has nothing to do. When the front speakers play the bass, one limiter turns all
main speakers down together, so that no sound moves to a side.

## What it can't do

- It doesn't know whether a speaker is small. Every speaker is large until you say otherwise.
- The [export for CamillaDSP](calibration.md#export-to-camilladsp) holds each speaker's level, delay and EQ, but not the
  crossovers and the LFE gain.
- An [IAMF file](../processing/iamf.md) in a stereo or mono room without a subwoofer is mixed down the way the file
  describes, which leaves the LFE out.
- It doesn't cut the top off the LFE channel: whatever a mix has there goes to the subwoofers.
