---
title: Centre the sound on your seat
---

A layout and its calibration are made for one place, the main seat. When you sit somewhere else, tap that place on the
plan of your room, and the sound centres there: closer speakers wait for the others and play quieter, and the surround
speakers share their sound anew.

:::caution[Status: tested in simulation only]
Tested with calculated rooms and a calculated sound. Nobody has reported listening to it in a real room yet.
:::

![Now playing with a seat saved as Armchair: the dot on the plan of the room is left of the middle, and under the plan are buttons for the main seat and the armchair.](../../../../../crates/gui/ui/e2e/screenshots/seat-desktop.png)

## What you need

- **Audio Ninja** [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about).
- **A [layout](saved-layouts.md) with real distances.** What changes is worked out from where the speakers stand, and the
  ready-made layouts have all of them 1 m away. Set the distances in the layout, or [measure them](measured-positions.md).
  The app reminds you if you haven't.
- **Better with a [calibration](calibration.md).** It makes the sound right at the main seat, and another seat gets that
  from it. What isn't right at the main seat won't be right at the others.

## In the app

1. Open **Now playing** and press **Change seat** under the plan of your room.
2. Tap where you sit. The front of the room is at the top. With a keyboard, move the dot with the arrow keys and press
   Enter.

The music plays on without a break. To go back, press **Main seat**.

To keep a place, press **Save seat** and give it a name, such as *Armchair*. It then has a button of its own. A saved
seat belongs to the layout that you saved it in. When you switch to another layout, you start at its main seat.
To remove one, sit there, press **Change seat** and then **Remove seat**.

The seat is for everyone: it stays until somebody changes it, also after a restart.

## From the command line

Places are in metres from the main seat: first to the right, then to the front. Left and back are negative.

```bash
audio-ninja seat here -1.2 0.3   # 1.2 m left, 0.3 m ahead
audio-ninja seat save Armchair
audio-ninja seat use main
audio-ninja seat use armchair
audio-ninja seat show            # what changes on each speaker
```

## Check it worked

Play something with a voice in the middle, and sit down there. The voice should come from between the front speakers
again, not from the one next to you.

## What changes, and what doesn't

| | At another seat |
|---|---|
| **When each speaker is heard** | A speaker that you sit closer to waits, so that all arrive together |
| **How loud each speaker is** | A closer one plays quieter, by 6 dB at half the distance and 12 dB at most. Nothing plays louder than before, so turn up the volume if you miss some |
| **Surround and height speakers** | Their sounds are shared between neighbours, so that they come from the same sides of you as at the main seat |
| **The front speakers** | Keep what they play, so that voices stay with the picture. You are taken to face it from wherever you sit |
| **Subwoofers** | Wait like the others, but keep their level: in a room, bass doesn't fall off with distance as other sound does |
| **Your wiring, and the calibration's delays, levels and EQ** | Stay. The changes come on top |
| **Headphones, and stereo zones in other rooms** | Nothing changes |
| **Phones and network speakers that are a speaker of this room** | Change like any other speaker |

## What it can't do

- **Only one seat at a time.** The main seat is off while another one is on, and somebody next to you hears what you
  would have heard there.
- **The EQ stays that of the main seat.** Peaks in the bass differ from place to place, and only a measurement finds them.
- **Walls and furniture don't count.** Far from the speakers, more of what you hear comes from the walls, and a closer
  speaker may then be turned down too much.
- **It doesn't follow you.** You tap each time. A phone with ultra-wideband (UWB) could do that by itself one day: it is
  task L10 on the [roadmap](../todo/index.md), and would be off until you turn it on.

## If something is wrong

- **There is no Change seat button** → no layout is set, or the daemon is older than the app → choose a
  [layout](preset-layouts.mdx), or [update the daemon](../get-started/update.md).
- **The sound is off at every seat but the main one** → check the distances in the layout.
- **The sound is off at the main seat too** → press **Main seat**, then [calibrate](calibration.md).
- **Another seat makes everything quieter** → that is the closest speakers being turned down. Turn up the volume.
