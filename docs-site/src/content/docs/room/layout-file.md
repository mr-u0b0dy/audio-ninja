---
title: Layout files
---

What is in the file that **Export** and `audio-ninja layout export` write, and that [an import](saved-layouts.md#share-a-layout)
reads. It is JSON, version 1.

## Example

```json
{
  "format": "audio-ninja-layout",
  "version": 1,
  "layout": {
    "name": "Living room",
    "based_on": "5.1",
    "speakers": [
      {
        "id": "FL",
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

## The file

| Field | Needed | Meaning |
|---|---|---|
| `format` | yes | Always `audio-ninja-layout` |
| `version` | yes | `1`. A file with a higher version than the daemon knows is refused |
| `layout.name` | yes | 1 to 64 characters |
| `layout.based_on` | no | The preset that the layout started from |
| `layout.speakers` | yes | 1 to 64 speakers |

Fields that the daemon doesn't know are ignored.

## A speaker

Only `id` is needed. Give each speaker an `azimuth` or a `label` as well: without either, it stands straight ahead.

| Field | Default | Meaning |
|---|---|---|
| `id` | none | 1 to 64 letters, digits, `-`, `_` or `.`, starting with a letter or digit. Each id only once. The wiring goes by it, so take the short names of the [presets](preset-layouts.mdx#short-names) where they fit |
| `name` | the id | 1 to 64 characters |
| `label` | none | The standard position, as an ITU-R BS.2051 label: see below. Each label only once |
| `kind` | `full_range` | `full_range` or `subwoofer`. A speaker with an `LFE` label is a subwoofer |
| `azimuth` | the label's, or 0 | Degrees from straight ahead, −180 to 180. Minus is left |
| `elevation` | 0, or the label's if there is no `azimuth` either | Degrees up from ear level, −90 to 90 |
| `distance` | 1 | Metres from your seat, above 0 and at most 100 |
| `max_spl_db` | 110 | The loudest the speaker plays. Kept, but nothing uses it yet |
| `latency` | 0 | Seconds. Kept, but nothing uses it yet: a speaker's delay is part of its [wiring](../speakers/wired.md) |

A label is a layer and an angle: `M` at ear level, `U` above, `B` below and `T+000` straight above you. The angle has a
sign and three digits, and **counts the other way round than `azimuth`**: `M+030` is 30° to the left. Subwoofers are
`LFE1` to `LFE4`.

## As a JSON Schema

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
