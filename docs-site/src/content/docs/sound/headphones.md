---
title: Listen on headphones
---

Audio Ninja can play each channel as if it came from a speaker in front of you or around you, mixed down to two ears. So
you hear all of a film in surround, not only its front channels.

:::caution[Status: tested in simulation only]
Checked by calculation, not by ear. Front, back and height come from the [measured ears](headphone-model.md) of a dummy
head, so how clear they are to you depends on how much your ears are like those.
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

**On an Android phone**, the [app](../speakers/phone-as-speaker.md) does this: open **Room → This phone** and choose
**Headphones**.

**On another computer**, start a network speaker that asks for a headphone mix. The daemon has to accept
[network speakers](../speakers/network-speakers.md), which is off unless you turn it on.

```bash
audio-ninja-speaker --id my-headphones --mode binaural
```

It plays the speakers of your layout from where they stand. In the app, it shows up under **Headphones** in the **Room**
view while it is connected.

## Use other ears

A version [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about) plays for the ears of a dummy
head, unless you choose others. The choice is for all headphones, also those on phones and other computers.

In the app, open **Sound** and choose under **Ears for headphones**:

- **Measured on a dummy head**: what it starts with.
- **Your own**: from a SOFA file that you load with **Load your own ears**. The choice shows up once a file is loaded.
- **None, a simple model**: left and right only, as in older versions. It changes the tone least.

Music plays on while you change it, so you can compare. On the command line:

```bash
audio-ninja processing ears my-ears.sofa     # load a file, and use it
audio-ninja processing set --ears measured   # or own, or model
audio-ninja processing ears                  # which ones are there
```

**Where to get a file**: some universities and companies measure ears or calculate them from photos or a scan, and give
you a SOFA file. Without one of your own, try some people's from a public collection and keep those that sound most
natural. The [SADIE II database](https://www.york.ac.uk/sadie-project/database.html) has 20 heads. Get
**HRIR (SOFA)** of one, and load the file inside with `48K` in its name. Each collection has its own
terms, so read them first.

**Which files work**: ones with impulse responses (`DataType` `FIR`) for two ears from at least 8 directions, up to 64 MB.
Only what playing needs is kept of it, in `own.ears` next to the setup file.

## Check it worked

Play stereo with a sound on the far left. It is loud in the left ear, and also there in the right one, a little later and
duller. Without the headphone mix, the right ear hears nothing of it. `audio-ninja processing show` also says which ears
are in use.

`audio-ninja processing show` says `Binaural:  on` for the first way. For the second, `audio-ninja sinks list` shows the
headphones apart from the outputs of the room.

## If something is wrong

- **The speakers sound thin or wrong** → Headphones mode is still on → turn it off.
- **Everything sounds from behind or above you** → the ears are too different from yours →
  [try others](#use-other-ears).
- **"The two ears don't hear sounds from the side at different times"** → the file is a test file, or has something else
  than ears in it → get another one.
- **"Your own ears are not there"** in the log → `own.ears` is gone or damaged → load the SOFA file again.
- **Too little bass from films** → the headphones get the LFE channel without the
  [10 dB](../room/how-bass-works.md) that speakers get → there is no setting for it yet.

## How it works

[How the headphone sound is made](headphone-model.md) says how, and what it can't do. A mix that was made for
headphones, which some IAMF files have, plays as it is.
