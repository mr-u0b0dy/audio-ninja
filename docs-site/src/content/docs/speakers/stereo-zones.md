---
title: What a stereo zone plays
---

A stereo zone plays a stereo mix of everything your layout plays. It is how speakers that can only take stereo join
in: Google Cast, DLNA and Sonos, Bluetooth, and network streams. Nothing is missing from the mix except the subwoofer
channel.

:::caution[Status: tested in simulation only]
Tested with simulated devices and with players on the same computer, not with real speakers.
:::

## How the mix is made

Each speaker of your layout goes to the left, the right or both:

| Speaker of the layout | Goes to | Level |
|---|---|---|
| The front pair | Its own side | Full |
| The centre, and speakers straight behind or above | Both sides | −3 dB |
| Every other speaker: sides, rears, heights | Its own side | −3 dB |
| Subwoofers (LFE) | Nowhere | |

- The mix follows the volume, loudness, dynamic range and [tone](../sound/tone.md) settings.
- The trim, delay and correction of the room's speakers don't change it, and neither does [bass
  management](../room/bass-management.md).
- The channels of a loud surround recording can add up to more than full level. The mix is then turned down for that
  moment, left and right together.

## Why it is late

Speakers that fetch their sound over the network store some of it before they play, often a second or more of it.
Audio Ninja can't stop them. It sends their sound up to 0.2 seconds early, and the rest is the delay that you see in
the app and in `audio-ninja dlna list` or `audio-ninja cast list`.

Nothing waits for a zone: the room plays on time, and the zone comes after it. You can tell Audio Ninja how much a
device stores, but that changes only what it assumes and shows. So a late zone belongs in another room.

An [output of the computer](wired.md#use-an-output-as-a-stereo-zone) is the exception. It plays the mix in time with
the room. So does a [network speaker that asks for the mix](network-speakers.md#headphones-and-stereo-mixes), which
joins by itself and isn't in the list of zones.

## Turn zones on and off

In the app, open **Room**. Everything that can be a zone is listed under **Stereo zones**, with a switch and how far
behind the room it plays. The kinds of speaker have their own pages:

- [Bluetooth speakers](bluetooth.md), also over [LE Audio](le-audio.md)
- [Auracast](auracast.md) speakers and earbuds, any number at once
- [DLNA and Sonos speakers](dlna.md)
- [Google Cast speakers](google-cast.md)
- [Anything that opens a web address](http-stream.md)

## Test tones and calibration

Test tones are heard in the zones too. The sounds that [calibration](../room/calibration.md) measures with aren't: zones
are silent while it runs, so that the microphone hears each speaker once.
