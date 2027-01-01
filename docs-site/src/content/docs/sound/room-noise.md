---
title: Stay audible over room noise
---

Somebody turns on the kitchen fan, and you lose the thread of the film. With a microphone in the room, Audio Ninja
hears the fan, plays a little louder while it runs, and goes back when it stops. It is off until you turn it on.

:::caution[Status: tested in simulation only]
Tested in calculated rooms, with calculated music and fans and recorded voices and knocks. Nobody has tried it with a
real microphone, speakers and a real fan yet.
:::

## Turn it on

You need Audio Ninja [0.2.0-rc.2 or newer](../get-started/update.md#which-version-a-page-is-about), and a
microphone on the computer that runs Audio Ninja, in the same room as the speakers. The one of a laptop or
webcam will do.

1. Wait for a quiet moment. How quiet your room can be is learnt from now on, and only noise above that counts.
2. In the app, open **Sound → Room noise** and turn on **Keep it audible over room noise**.
3. Choose the **Microphone**, if the computer has several.
4. Play something. The app says **Learning how the room sounds…** for 10 to 25 seconds. Then it shows the noise and
   how much louder it plays.

| Setting | What it does |
|---|---|
| **What gets louder** | **Everything**, as if you turned the volume up. **Only voices** lifts just the range that makes speech clear, around 2 kHz |
| **At most** | How much louder it may get: 3 to 12 dB, and 6 unless you change it. 6 dB is clearly louder, 10 dB sounds about twice as loud |

On the command line:

```bash
audio-ninja room-noise on                                   # with the default microphone
audio-ninja room-noise on --device "USB Mic" --lift voices --most-db 4
audio-ninja room-noise show
audio-ninja room-noise off
```

## What to expect

- **It is slow on purpose.** It waits about 4 seconds to see whether a noise stays, gets louder by 1 dB a second, and
  quieter by 1 dB in 5 seconds.
- **Talking, a door or a knock change nothing**, because they come and go.
- **The music doesn't raise itself.** What the speakers play is taken out of what the microphone hears first.
- **Loud music stays as it is.** The app says **Too quiet to matter** when the noise is far below the music.
- **The volume has the last word.** It never gets louder than at full volume, and at volume 0 nothing plays.
- **In Night mode** it gets at most 3 dB louder.

## When it doesn't work

- **"The microphone doesn't hear what plays"** → it is in another room, muted, or not the one you meant.
- **Nothing gets louder although it is noisy** → it was already noisy when you turned it on. Turn it off and on again
  in a quiet moment. If the volume is all the way up, there is nothing left to add.
- **It gets louder and quieter for no reason** → many laptops turn their microphone up and down by themselves. Turn
  off *automatic gain* or *enhancements* for the microphone in the system's sound settings, or use another one.
- **"... plays seconds late"** → Google Cast, DLNA and HTTP streams play whenever they like, so their sound can't be
  told from noise. It works with outputs of the computer, network speakers and Snapcast.
- **In Headphones mode** it does nothing, and while a calibration measures it waits.
- **Your phone's microphone** can't be used for this, only for [calibration](../room/phone-microphone.md).

## Your privacy

The microphone is open only while this is on and something plays, and closes 5 seconds after that. Audio Ninja works
out how loud six ranges of pitch are. It doesn't record, recognise or send anything.

## How it works

1. The daemon knows what every speaker plays and when. From that it learns how the room carries the sound to the
   microphone, echoes up to a third of a second included, and works out what the microphone should hear.
2. It takes that away from what the microphone really hears. The rest is noise, and a little music that the model
   missed. How little is measured too, so that it isn't mistaken for noise.
3. In each of six ranges from 180 Hz to 7.5 kHz, it keeps the lowest level of the last 4 seconds. That leaves the fan
   and drops the talking.
4. It compares this with the quietest it has been, and with how loud the music is there. Music 12 dB above the noise
   is easy to hear, so more isn't added. Ranges that matter more to speech count more.

When the microphone is moved, it learns the room again for up to 20 seconds and changes nothing meanwhile.

On the computer we tested with, it takes 0.4% of one processor core for two speakers, and 3% for sixteen.

The API is in the [reference](../api/reference.md#get-room-noise).
