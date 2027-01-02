---
title: How speakers stay in time
---

Audio Ninja decides for every moment of the music when it should be heard, and has each speaker meet that time. The
daemon's clock is the reference. Outputs of the computer are corrected by it, and speakers on the network follow it by
themselves.

:::caution[Status: tested in simulation only]
The numbers here come from tests with simulated devices and with programs on one computer. How close real speakers get
has not been measured yet. You can [measure yours](measure-sync.md).
:::

## Why it is hard

- **Nothing starts at once.** A sound card takes sound in portions and plays it a little later. How much later differs
  from one to the next.
- **No two clocks run alike.** Two sound cards that both say 48,000 samples a second drift apart by a few thousandths
  of a second every minute.
- **Networks are uneven.** The same packet can take a fraction of a millisecond or twenty.

You hear differences of tens of milliseconds as an echo. Much smaller ones move the place a sound seems to come from.

## Starting together

When you press play, the daemon picks a moment a little in the future: at least 50 ms, or as long as the slowest
speaker needs. Speakers on the network get their sound before that moment, so that it is there in time: [between 10
and 450 ms](protocols.md#how-early-sound-is-sent). That is why the music starts a little after you press play.

A sound card starts with its next portion, up to one portion late. As soon as it reports when its first sound is
heard, the daemon skips or adds what is missing, once.

A [Bluetooth speaker that is one speaker of the room](bluetooth.md#as-one-speaker) needs about 0.2 seconds more than
the others, or 0.1 with [LE Audio](le-audio.md). Everything else then waits for it. For a
[stereo zone](stereo-zones.md#why-it-is-late), nothing waits.

## Staying in time

- **Outputs of the computer**: the daemon compares each with the schedule ten times a second. When one is more than
  0.3 ms off on average, it skips or repeats single samples, which is hard to hear.
- **Audio Ninja speakers** do the same by themselves, twenty times a second and from 0.2 ms on. If one is more than 1
  ms off, after a dropout for example, it corrects that in one step, which you can hear.
- **Snapcast and Sendspin players** keep in step in their own way, with the clock that the daemon gives them.
- **AES67 receivers** follow the [PTP clock](aes67.md#which-clock-is-used) that the daemon follows too, or gives.

An error of more than 250 ms on an output of the computer isn't corrected: something else is wrong then.

## Time sync for network speakers

An Audio Ninja speaker, which can be a computer, an Android phone or an ESP32 board, asks the daemon for the time once a
second and learns from many answers how far apart the two clocks are and how fast they drift. Only the fastest answers
count, so a busy network doesn't spoil the result. In simulation, with delays of 0.2 to 5 ms each way, the speaker's
idea of the time was right to within 1 ms. [Network protocols](protocols.md#clock-service) describes the messages.

When a packet is lost, the speaker fills the gap: with silence, or with a guess if the sound is sent as Opus. A packet
that comes too late is dropped.

## See how close they are

- **In the app**, **Health** shows how far each output of the computer is from the schedule while it plays, and the
  latency of all of them. Speakers on the network don't report how close they are, so they get no number.
- **On the command line**, `audio-ninja latency` shows how long sound takes to each output, and the error of the main
  one.
- **An Audio Ninja speaker** prints its own `timing` every 10 seconds.

All these are what the devices report. An amplifier, a TV or a radio link adds time that no device tells. A microphone
hears it.

## Measuring sync with a microphone

- [Calibration](../room/calibration.md) measures when each speaker is heard at your seat and sets the delays for you.
- [Measure sync](measure-sync.md) plays clicks and tells you how far apart the speakers are. It changes nothing.
