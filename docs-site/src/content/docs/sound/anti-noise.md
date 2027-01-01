---
title: Cancel hum at your seat
---

A fridge, a fan or a transformer hums on one or a few low notes that hardly change. With a microphone at your seat, Audio
Ninja can play the opposite of that hum, so that less of it is left there. This is an experiment.

:::caution[Status: experimental, tested in simulation only]
It works in calculated rooms. Nobody has tried it with a real hum, microphone and speakers yet, and it may not work in
yours. It isn't in the downloads: you build it yourself.
:::

## What it can't do

- **Only steady hums from 30 to 200 Hz**, up to three notes at once. Sound needs longer through the computer than through
  the air, so only what will still be the same a moment later can be met. Voices, traffic and rain can't.
- **Only about a head's width around the microphone.** Elsewhere in the room the hum can get louder.
- **Only while nothing plays.** It can't tell a hum from the bass of the music. It fades out when something starts, and
  looks for the hum again 3 seconds after it ends.
- **Only on speakers that are wired to this computer.** Network and Bluetooth speakers are never used.

## What you need

- **The source code of Audio Ninja** [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about), to
  [build it yourself](#build-it-in)
- **A microphone on the computer that runs Audio Ninja**, placed where your head is. The one of a phone can't be used
- **Wired speakers that play low notes**, best a subwoofer. It uses up to four subwoofers, or the nearest speakers when
  there are fewer than two

## Build it in

Build Audio Ninja [from its source](../get-started/install.md), and then the daemon once more, in the same folder:

```bash
cargo install --path crates/daemon --features anc
```

Stop the daemon that runs, and start this one.

## Turn it on

1. Put the microphone where your head is, and turn off its *automatic gain* or *enhancements* in the system's sound
   settings.
2. Stop the music, and let the hum run.
3. In the app, open **Sound → Hum at your seat (experimental)** and choose the **Microphone at your seat**.
4. Turn on **Play the opposite of a steady low hum**.

Or on the command line:

```bash
audio-ninja anti-noise on --device "USB Mic"
audio-ninja anti-noise show
audio-ninja anti-noise off
```

It listens for about 4 seconds. Then each speaker plays the hum's own notes very softly for a few seconds, which tells
how it arrives at the microphone. After that the hum gets quieter within a few seconds.

It is off whenever the daemon starts. Only the microphone is remembered.

## Check it worked

The app says how much quieter the microphone hears each note, such as **60 Hz 18 dB quieter**. Put your ear beside the
microphone, turn it off, and listen whether the hum comes back. 10 dB less sounds about half as loud.

## What keeps it safe

It plays sound that you didn't choose, so it has limits that can't be changed:

- **It is never loud.** At the microphone, the anti-noise is at most 3 dB louder than the hum was, and no speaker gets
  more than −18 dB of full level. The volume doesn't change it.
- **It stops when the microphone hears more than before**: when the hum is 3 dB louder, or everything below about 250 Hz
  together 6 dB. Talking beside the microphone can do that too.
- **It stops when the microphone falls silent**, an output or the wiring changes, or the daemon stalls.
- **It fades out within 60 thousandths of a second** whenever it stops. What the output has already taken still plays.
- **After three failures it stays silent** until you turn it on again.

If something around the speakers changes while it plays, it can make the hum louder for a moment. In the calculated rooms
that was 6 dB for a third of a second.

## If something is wrong

- **It goes on listening** → the hum isn't steady enough, is above 200 Hz, or hardly stands out → move the microphone
  closer to where you hear it.
- **"The microphone hardly hears the speakers, or they are too weak for this hum"** → small speakers can't play such low
  notes → use a subwoofer, or turn up its amplifier.
- **It stops because the hum didn't get quieter** → many laptops turn their microphone up and down by themselves → turn
  that off, or use another microphone.
- **The app says that the hum is quieter, and you hear more of it** → the microphone's cable may pick up a hum from the
  mains that isn't in the room → use a USB microphone, or another socket.

## Your privacy

While this is on, the microphone is open whenever nothing plays. Audio Ninja looks for steady low notes in the last 4
seconds. It doesn't record, recognise or send anything.

## How it works

1. **Find the hum.** A note counts if it stands out by 18 dB from what is next to it, and keeps its loudness and its
   frequency for 4 seconds.
2. **Measure the way.** Each speaker plays the note, then upside down, then as before. The difference is what this speaker
   adds at the microphone, whatever else is heard.
3. **Cancel.** For each note, one number says how loud and how far shifted the anti-noise has to arrive. Twenty times a
   second it is moved a little towards less of what is left. This is the *filtered-x LMS* algorithm for a single
   frequency. It also follows a hum whose frequency wanders, as the mains do.

In calculated rooms with echoes, a single note from 60 to 120 Hz was 33 to 48 dB quieter at the microphone after 10
seconds, and three notes that wander were 13 to 24 dB quieter. A real room will give less. On the computer we tested with,
it takes 0.1% of one processor core for two speakers.

The API is in the [reference](../api/reference.md#get-anti-noise).
