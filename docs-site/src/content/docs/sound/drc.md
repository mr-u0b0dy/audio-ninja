---
title: Make quiet parts louder
---

Films have whispers and explosions. At night, or when speech drowns in the effects, *compression* brings the quiet parts
up and leaves the loud ones where they are.

:::caution[Status: tested in simulation only]
Checked with test signals, not by ear.
:::

## Turn it on

In the app, open **Sound** and choose a listening mode:

- **Night** for low volume: quiet passages come up the most.
- **Clear dialogue** for speech under loud effects. It works on the whole mix and doesn't pick out the voices.
- **Movie** for a little of it.

These modes also set [one loudness](loudness.md) for every title. To choose compression alone, use **Compression** under
**Loudness**. On the command line:

```bash
audio-ninja processing set --drc music      # what Night uses
audio-ninja processing set --drc speech     # what Clear dialogue uses
audio-ninja processing set --drc cinema     # what Movie uses
audio-ninja processing set --drc off
```

It applies at once, to everything that plays, and is saved.

## The presets

| Preset | Quiet parts come up by | Starts at | Ratio | Reacts in about | Lets go in about |
|---|---|---|---|---|---|
| `music` | 13.5 dB | −18 dBFS | 4:1 | 10 ms | 100 ms |
| `speech` | 10.7 dB | −16 dBFS | 3:1 | 5 ms | 80 ms |
| `cinema` | 7 dB | −14 dBFS | 2:1 | 20 ms | 150 ms |

## Check it worked

```bash
audio-ninja processing show
```

The line `DRC:` names the preset. Play a quiet scene: it is clearly louder than before. A loud one is about as loud as it
was.

## If something is wrong

- **Everything is louder** → that is what it does to all but the loudest parts → turn the volume down, or turn
  [one loudness](loudness.md) on as well.
- **The background goes up and down with the voices** → the preset is too strong for this title → take `cinema`.
- **It sounds flat** → there is less difference between loud and quiet, on purpose → choose the listening mode **Music**,
  which changes nothing.

## How it works

[What happens to the sound, in order](processing-order.md#compression) says what the numbers mean.
