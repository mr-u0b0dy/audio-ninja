---
title: Save and share layouts
---

Move the speakers of a layout to where yours stand, keep a layout for each way you listen, such as the sofa and the
desk, and switch between them while music plays.

:::caution[Status: tested in simulation only]
Switching while music plays was tested with outputs that make no sound. Nobody has listened to it on real speakers yet.
:::

## What you need

- The daemon [running](../get-started/quick-start.md)
- The angle and distance of each speaker from your seat, as well as you can measure them

## Move the speakers

[The calibration microphone can measure](measured-positions.md) where wired speakers stand. To do
it by hand, open **Room → Edit layout** in the app.

1. Under **Start from a preset**, choose the [one closest to your room](preset-layouts.mdx).
2. Drag each speaker to where it stands. Or select it and type its **Angle**, **Height** and **Distance**: straight ahead
   is 0°, and minus is left.
3. If you have a speaker that the preset lacks, press **Add speaker** and choose its **Standard position**.
4. Give the layout a name and press **Save layout**.
5. If you are already playing on it, the change applies at once. Otherwise press **Use this layout**.

A speaker that stands a little off its standard position keeps it: it still plays everything that was
[made for that place](any-mix.md).

The command line can't move speakers. It can save a preset or the layout in use:

```bash
audio-ninja layout new 5.1 "Living room"   # a copy of a preset
audio-ninja layout save "Desk"             # the layout in use now
```

## Save and switch

In the app, open **Room** and choose the layout under **Layout**. On the command line:

```bash
audio-ninja layout list
audio-ninja layout use "Living room"
```

```text
  id                       name                     speakers  based on
* living-room              Living room              6  5.1
  desk                     Desk                     6  5.1
```

`*` marks the layout in use. The id is made from the first name you gave the layout, and stays when you
[rename it](../reference/command-line.md). If two layouts have the same name, use the id.

### Switching while audio plays

The sound fades out, the layout changes, and the sound fades back in, 20 ms each way. If the new layout plays on other
outputs, the gap is a little longer. Playback goes on at the same place.

If the new layout can't play, the old one plays on. A switch to other speakers is refused while a
[calibration](calibration.md) runs.

### Wiring

A switch keeps the wiring of every speaker that is in both layouts, with its level, delay and EQ. A speaker that is only
in the new one gets the wiring it had when that layout was last in use, unless another speaker plays on that channel now.

`layout use` lists the speakers that have no output after the switch. They are silent until you
[wire them](../speakers/wired.md). If you never wired speakers by hand, one output plays every layout and there is
nothing to do.

## Share a layout

In the app, use **Export** and **Import a file** in the layout editor. On the command line:

```bash
audio-ninja layout export "Living room" living-room.layout.json
audio-ninja layout import living-room.layout.json
```

An import always adds a new saved layout and doesn't play on it. The file holds the speakers and their positions. It
doesn't hold the wiring, the [bass settings](bass-management.md) or your [saved seats](follow-the-listener.md).

### The file

It is JSON, and you can write one yourself: see [Layout files](layout-file.md).

## Check it worked

Open **Now playing** and play something. The plan shows your speakers where you put them, and the ones that play glow.

## If something is wrong

- **"Not wired to an output yet"** → the layout has speakers that never had an output → [wire them](../speakers/wired.md).
- **"more than one layout is called …"** → you imported or saved the same name twice → use the id that `layout list` shows.
- **"a calibration is running"** → the speakers can't change while they are measured → wait, or run
  `audio-ninja calibration cancel`.
- **"100 layouts are saved already"** → that is the most it keeps → delete one with `audio-ninja layout delete`.
