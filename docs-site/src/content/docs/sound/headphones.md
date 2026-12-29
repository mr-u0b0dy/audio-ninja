---
title: Listen on headphones
---

Audio Ninja can play each channel as if it came from a speaker in front of you or around you, mixed down to two ears. So
you hear all of a film in surround, not only its front channels.

:::caution[Status: tested in simulation only]
Checked by calculation, not by ear. Left and right are clear. Front, back and height are weak, because the
[model of the head](headphone-model.md) is simple.
:::

## Headphones on the daemon's computer

Connect them to the output that your front speakers play on, or choose their output under **Settings → Outputs and
inputs**. Then, in the app, open **Sound** and tick **Headphones mode** under **Output**. On the command line:

```bash
audio-ninja processing set --binaural true
audio-ninja processing set --binaural false   # back to the speakers
```

**Everything plays the headphone mix now**, also speakers and stereo zones. Turn it off to hear the room again.

## Headphones while the room plays

To leave the room alone, start a network speaker that asks for a headphone mix, on any computer with headphones. The
daemon has to accept [network speakers](../speakers/network-speakers.md), which is off unless you turn it on.

```bash
audio-ninja-speaker --id my-headphones --mode binaural
```

It plays the speakers of your layout from where they stand. In the app, it shows up under **Headphones** in the **Room**
view while it is connected.

## Check it worked

Play stereo with a sound on the far left. It is loud in the left ear, and also there in the right one, a little later and
duller. Without the headphone mix, the right ear hears nothing of it.

`audio-ninja processing show` says `Binaural:  on` for the first way. For the second, `audio-ninja sinks list` shows the
headphones apart from the outputs of the room.

## If something is wrong

- **A film with 6.1 sound comes from the middle only** → a known fault of Headphones mode with 7 channels → use a network
  speaker with `--mode binaural`, or turn Headphones mode off.
- **The speakers sound thin or wrong** → Headphones mode is still on → turn it off.
- **Too little bass from films** → the headphones get the LFE channel without the
  [10 dB](../room/how-bass-works.md) that speakers get → there is no setting for it yet.

## How it works

[How the headphone sound is made](headphone-model.md) says how, and what the model can't do. A mix that was made for
headphones, which some IAMF files have, plays as it is.
