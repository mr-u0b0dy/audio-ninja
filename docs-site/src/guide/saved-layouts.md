# Saved speaker layouts

Keep a layout for each way you listen, like the sofa and the desk, switch between them
while music plays, and share them as files.

## Save and switch

```bash
audio-ninja layout new 5.1 "Living room"   # a copy of a preset, to change later
audio-ninja layout save "Desk"             # the layout in use now
audio-ninja layout list                    # * marks the active one
audio-ninja layout use "Living room"
```

In the new app, **Room → Edit layout** does the same and lets you
[drag the speakers](gui-quick-reference.md#the-layout-editor) to where they stand. The
previous GUI has it under **Speakers → Saved layouts**, without the dragging. Over the API,
[`PUT /layouts/{id}`](../api/reference.md#put-layouts-id) changes a saved layout.

- Each saved layout has an **id** made from its first name (`living-room`). It stays when
  you rename the layout.
- The **active** layout is the saved one in use. Changing it applies at once. Setting an
  unsaved layout (`audio-ninja layout set 5.1`) leaves no saved layout active.
- Deleting the active layout changes nothing that plays.

## Wiring

A switch keeps the wiring of every speaker whose id is in both layouts, with its trim,
delay and EQ. A speaker that is only in the new layout gets the wiring it had when that
layout was last in use, unless another speaker plays on that channel now. The answer (and
`layout use`) lists the speakers left without a working output; they are silent until you
[wire them](configuration.md#setting-things-up).

If the speakers are not wired by hand, the default output plays every layout and there is
nothing to wire.

## Switching while audio plays

The sound fades out, the layout changes, and the sound fades back in, 20 ms each way, so
there is no click. If the new layout plays on other outputs, the engine first lets the old
ones finish what they hold and then opens the new ones; that gap is a little longer, and
playback carries on at the same place. A layout the engine cannot play is refused, and the
old one plays on. While a calibration runs, a switch is refused.

This is tested with simulated outputs only.

## Share a layout

```bash
audio-ninja layout export "Living room" living-room.layout.json
audio-ninja layout import living-room.layout.json
```

An import always adds a new saved layout and does not play on it. The file holds the
speakers and their positions, not the wiring, which names the outputs of your computer.
Exporting an imported layout gives the same file again.

### The file

```json
{
  "format": "audio-ninja-layout",
  "version": 1,
  "layout": {
    "name": "Living room",
    "based_on": "5.1",
    "speakers": [
      {
        "id": "left",
        "name": "Bookshelf left",
        "label": "M+030",
        "kind": "full_range",
        "azimuth": -28.0,
        "elevation": 0.0,
        "distance": 2.6,
        "max_spl_db": 110.0,
        "latency": 0.0
      }
    ]
  }
}
```

| Field | Needed | Meaning |
|---|---|---|
| `format` | yes | Always `audio-ninja-layout` |
| `version` | yes | `1`. A daemon refuses a file with a higher version than it knows |
| `layout.name` | yes | 1 to 64 characters |
| `layout.based_on` | no | The preset the layout started from |
| `layout.speakers` | yes | 1 to 64 speakers |

Each speaker has the fields of the
[API's layout speakers](../api/reference.md#layout-configuration). `id` is needed, and an
`azimuth` or a `label` should say where the speaker is. The others have defaults: `name` is
the id, `kind` is `full_range` (`subwoofer` with an `LFE` label), `elevation` is 0 (or the
label's), `distance` is 1 m, `max_spl_db` is 110 and `latency` is 0. Fields a reader does
not know are ignored; a change that must not be ignored gets a new `version`.

As a JSON Schema:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "Audio Ninja speaker layout, version 1",
  "type": "object",
  "required": ["format", "version", "layout"],
  "properties": {
    "format": { "const": "audio-ninja-layout" },
    "version": { "const": 1 },
    "layout": {
      "type": "object",
      "required": ["name", "speakers"],
      "properties": {
        "name": { "type": "string", "minLength": 1, "maxLength": 64 },
        "based_on": { "type": "string" },
        "speakers": {
          "type": "array",
          "minItems": 1,
          "maxItems": 64,
          "items": {
            "type": "object",
            "required": ["id"],
            "properties": {
              "id": { "type": "string", "pattern": "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$" },
              "name": { "type": "string", "minLength": 1, "maxLength": 64 },
              "label": {
                "type": "string",
                "pattern": "^([MUB][+-](0[0-9]{2}|1[0-7][0-9]|180)|T[+-]000|LFE[1-4])$"
              },
              "kind": { "enum": ["full_range", "subwoofer"] },
              "azimuth": { "type": "number", "minimum": -180, "maximum": 180 },
              "elevation": { "type": "number", "minimum": -90, "maximum": 90 },
              "distance": { "type": "number", "exclusiveMinimum": 0, "maximum": 100 },
              "max_spl_db": { "type": "number" },
              "latency": { "type": "number", "minimum": 0 }
            }
          }
        }
      }
    }
  }
}
```

Speaker ids and labels must also be unique within the layout.

## Next steps

- **[Configuration](configuration.md)**: wiring, and where the daemon keeps saved layouts
- **[API reference](../api/reference.md#saved-layouts)**: every endpoint
