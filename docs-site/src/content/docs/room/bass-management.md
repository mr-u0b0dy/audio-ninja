---
title: Bass management
---

Small speakers can't play deep bass, and films carry a bass channel of their own, the LFE.
Bass management gives both to the speakers that can play them: up to four subwoofers, or the large
speakers at the front when there is no subwoofer. It works in every room with a
[speaker layout](preset-layouts.mdx).

## What you set

**Small or large.** Every speaker starts as *large* and plays its whole range. Make a speaker
*small* and its bass below the crossover goes to the subwoofers. The two halves add up to exactly the
original level (a 4th-order Linkwitz-Riley crossover).

**The crossover.** 80 Hz fits most small speakers; 40 to 250 Hz is possible. Choose it a little above
the lowest note the speaker plays well: its data sheet says "from 65 Hz", so 80 Hz.

**The LFE gain.** The LFE channel is recorded 10 dB lower than the others, so it plays 10 dB louder
here. That is right for a subwoofer that is as loud as your other speakers, which is what
[calibration](calibration.md) aims for.

:::caution[If an AV receiver plays your speakers]
A receiver connected over HDMI adds the 10 dB and does its own crossovers. Set the LFE gain to 0 dB
and leave every speaker large, or both will do the work and the bass is far too loud.
:::

## In the app

**Room → Edit layout**, then select a speaker. Under **Bass** you choose small or large and the
crossover, see each subwoofer's level and delay, and set the LFE channel's gain. A change applies at
once.

## From the command line

```bash
audio-ninja bass show
audio-ninja bass set --small all --large FL,FR    # everything but the fronts
audio-ninja bass set --small C --crossover 100
audio-ninja bass set --lfe-gain 0                 # an AV receiver adds the 10 dB
```

The API is [`/bass`](../api/reference.md#bass-management). Settings belong to the speaker, by its id,
as the wiring does. They hold in every layout with that speaker, and stay when you move it.

## Several subwoofers

All subwoofers play the same bass, each at an equal share, so four are as loud as one when their sound
arrives together. A mix with two LFE channels (22.2) plays each on the subwoofer labelled `LFE1` or
`LFE2`.

A subwoofer's own level and delay are its wiring's trim and delay. Calibration measures each one and
fills them in. By hand:

```bash
audio-ninja routing set FL=null:8@0 FR=null:8@1 LFE=null:8@2,trim=-3,delay=4.5 LFE2=null:8@3,trim=-1
```

Only subwoofers that have an output count: one that is in the layout but not wired gets no
bass, and the others take its share.

## Without a subwoofer

The LFE and the bass of small speakers go to the large speakers at (or nearest to) front left and
right. If the fronts are small too, every speaker keeps its own bass and the LFE is left out, because
nothing there could play it. So make small fronts *small* even without a subwoofer: it spares them the
LFE.

## What isn't changed

- **Headphones and stereo zones** keep the whole sound of every channel: the crossovers are only in
  the room's own speakers. A stereo zone leaves out the LFE, as a stereo version of a film does.
  Headphones play it as recorded, without the 10 dB.
- **A network speaker that asks for one channel** (`--mode channel:LFE`) is a room speaker, so it gets
  the managed bass.
- **The test tone and calibration** go to the bare speaker.
- **Without a layout** the channels go out as they are.
- **The room as a headphone render** (`processing set --binaural true`) has no bass management.

## Loud bass

The gain, and the bass of many speakers in one place, can add up to more than digital full scale. A
limiter for the subwoofers alone then turns them down for a moment, and the music from the other
speakers stays as it is. It comes after the volume, so at normal listening levels it does nothing.
Bass on the front speakers is limited together with all main speakers, to keep the sound in its place.

## Limits

- Tested in simulation only: the numbers come from tests, not from a measured room.
- The [CamillaDSP export](calibration.md) holds each speaker's trim, delay and EQ, not the crossovers
  and the LFE gain.
- An [IAMF file](../processing/iamf.md) played in a stereo or mono room without a subwoofer is mixed down
  the way the file describes, which leaves the LFE out.
- There is no extra low-pass on the LFE channel; mixes have none above 120 Hz.
