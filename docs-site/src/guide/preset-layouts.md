# Preset speaker layouts

Pick the layout closest to your room, then change what differs. There are 27, from a single
speaker to 22.2.

```bash
audio-ninja layout presets              # all of them, by group
audio-ninja layout set 5.1.4            # play on one
audio-ninja layout new 5.1.4 "Attic"    # or save a copy to change
```

In the new app they are in the [layout editor](gui-quick-reference.md#the-layout-editor), under
**Room → Edit layout**, and in the previous GUI under **Speakers → Layout**. Over the API, [`GET /layouts/presets`](../api/reference.md#get-layouts-presets) lists them with their
speakers.

## Which ones there are

The numbers count speakers at ear level, subwoofers, height speakers and, if there is a
fourth, speakers below ear level.

| Group | Presets |
|---|---|
| Small rooms | `mono`, `stereo`, `2.1`, `3.0`, `3.1`, `3.1.2`, `quad` |
| Home theatre extras | `5.1.4-wides`, `7.2.4`, `9.1.4`, `9.2.6`, `9.1-height`, `10.1-height`, `11.1-height`, `13.1-height` |
| IAMF | `mono`, `stereo`, `3.0`, `3.1.2`, `5.1`, `5.1.2`, `5.1.4`, `7.1`, `7.1.2`, `7.1.4`, `7.1.5.4`, `9.1.6`, `22.2` |
| Studio and broadcast (ITU-R BS.2051 sound systems A to J) | `stereo`, `5.1`, `5.1.2`, `5.1.4`, `5.1.4.1`, `7.2.3`, `9.1.4-screen`, `22.2`, `7.1`, `7.1.4` |

- **`9.1.4` or `9.1.4-screen`**: the first has wide speakers at 60°, between the fronts and
  the sides; the second is BS.2051's system G, with two extra speakers at the edges of the screen.
- **The `-height` layouts** have each height speaker straight above one at ear level, in the
  style of Auro-3D: 9.1 has them above the fronts and surrounds, 10.1 adds one overhead,
  11.1 one above the centre, and 13.1 a rear pair at ear level. They are not certified or
  endorsed by the format's owner.
- **Other names** work too: `2.0` for `stereo`, `4.0` for `quad`, `1.0` for `mono`, and the
  standard's own, like `4+5+0` for `5.1.4` or `9+10+3` for `22.2`.

## Where the speakers go

Each speaker stands at the nominal position of its ITU-R BS.2051 label, 1 m away:

| Place | Azimuth, each side | Elevation |
|---|---|---|
| Front | 30° (45° in `quad`) | 0° |
| Screen edge | 15° | 0° |
| Wide | 60° | 0° |
| Side | 110° in 5.x and 9.1 to 11.1 with heights, 90° with a rear pair | 0° |
| Rear | 135° | 0° |
| Height, front | 30° above 5.x and in the `-height` layouts, otherwise 45° | 30° |
| Height, side | 90° | 30° |
| Height, rear | 110° above 5.x and in the `-height` layouts, otherwise 135° | 30° |
| Overhead | straight up | 90° |
| Below | 45° and 135°, and the centre | −30° |

`7.2.3` has a single rear height speaker, straight behind you and 45° up.

A test checks every angle against the tables of BS.2051-3, taken from the EBU's reference
renderer for ITU-R BS.2127; AOM's IAMF renderer has the same ones. Three things are not in them:

- `quad` is in no standard: its speakers stand in the corners of a square.
- The standard puts the screen-edge speakers wherever your screen ends. Change their
  azimuth to match yours.
- A subwoofer's place matters little for direction. The presets draw the first front left and
  the second front right, where BS.2051 has them in its larger systems.

Your room will differ, and the standard allows for that: heights may be 30° to 55° up in most
layouts, for example. Save a copy and enter where your speakers really are.

## Changing between presets

The same place has the same speaker id in every preset (`FL` is front left, `TFL` the front
left height speaker), so speakers that are in both keep their [wiring](configuration.md#setting-things-up).
