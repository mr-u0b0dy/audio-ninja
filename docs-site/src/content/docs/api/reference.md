---
title: API reference
---

Every address of the HTTP API of version 0.1. [HTTP API](index.md) shows how to call it, from this computer and from
others, and what goes wrong when.

The addresses here go after `http://127.0.0.1:8080/api/v1`, or after your daemon's own address. Under *Send*, `{…}` is
part of the address, `?…` goes behind it, and everything else is a field of a JSON body. A field can be left out unless
it says *required*. What to send and the answers come from the [OpenAPI
file](../../../../../crates/daemon/openapi.yaml); the examples and the notes under them are written by hand.

Some words mean the same everywhere:

- A **sink** is an output, named by an id: `cpal:default` or `cpal:hdmi:CARD=PCH,DEV=0` for a device of the computer,
  `null:8` for one with 8 channels that makes no sound, `rtp:…`, `snapcast:…`, `sendspin:…`, `aes67`, `http:…`,
  `dlna:…` and `cast:…` for the others.
- **Positions and lengths** of audio are in frames: one sample of every channel. 48000 frames are a second at 48 kHz.
- **Levels** are in dBFS: 0 is the loudest there is, and −120 is silence.
- **Angles** are in degrees, positive to the right and up.

## Status & info

### `GET /status`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get daemon status.

<!-- By hand from here -->

```json
{ "status": "running", "version": "0.1.0", "uptime_secs": 3600 }
```

### `GET /info`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get daemon information.

<!-- By hand from here -->

```json
{
  "name": "Audio Ninja Engine",
  "version": "0.1.0",
  "features": ["IAMF", "VBAP", "HOA", "RTP Transport", "Room Calibration"]
}
```

`features` is a fixed list of names. It says nothing about what this daemon was built or started with.

### `GET /config`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get the stored setup, where it is kept, and any problems.

<!-- By hand from here -->

```json
{
  "path": "/home/you/.config/audio-ninja/daemon.toml",
  "persistent": true,
  "config": {
    "version": 3,
    "default_sink": "null:8",
    "processing": {
      "loudness": null, "drc": "music", "headroom_db": 3.0, "binaural": false, "volume_db": 0.0, "spread": "front"
    }
  },
  "warnings": []
}
```

- `config` has the parts of the [setup file](../reference/configuration.md#the-setup-file) that are set. It is the setup
  as you chose it, which can differ from what plays: the wiring to an unplugged device stays here, with a warning.
- `persistent` is `false` when changes aren't saved, because a newer version wrote the file or it can't be read. With
  `--no-config`, `path` and `config` are `null`.

### `GET /auth/pairing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

What another device needs to connect, for the QR code. Needs the token like everything else, and so tells a device on
the network only what it knows already. `open` is false while the daemon listens only to its own computer: start it
with `--bind 0.0.0.0` to let other devices in.

| Answer | Meaning |
| --- | --- |
| `200` | The addresses and the token; never cached |
| `401` | The token is missing or wrong |

<!-- By hand from here -->

### `POST /auth/token/rotate`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Make a new API token; the old one stops working at once. Saved to the token file next to the setup file (owner-only on
Unix). With `--no-config` the new token lives only until the daemon stops.

| Answer | Meaning |
| --- | --- |
| `200` | The new token |
| `401` | The token is missing or wrong |
| `500` | The new token could not be saved; the old one still works |

<!-- By hand from here -->

```json
{ "token": "3f9c2a7e5b1d4c8fa06e92d17b3c5a4e8d2f1b6c9a0e7d3f5b8c1a4e6d9f2b7c", "saved": true }
```

`saved` is `false` with `--no-config`.

## Speaker management

These are the speakers on the network. The speakers of your room are in the [layout](#layout-configuration), and every
output, those of the computer included, is in [`GET /sinks`](#get-sinks).

### `GET /speakers`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The speakers on the network. Audio Ninja speakers, Snapcast clients, Sendspin players, DLNA renderers and Google Cast
devices. They join by themselves. Each is also an output with the same id, in `GET /sinks`.

<!-- By hand from here -->

```json
[
  { "id": "rtp:kitchen", "name": "Kitchen (network speaker)", "kind": "network_speaker", "online": true, "playing": true },
  { "id": "snapcast:hall", "name": "Hall (Snapcast)", "kind": "snapcast", "online": true, "playing": false }
]
```

- `kind` is `network_speaker`, `snapcast`, `sendspin`, `dlna` or `cast`.
- `online` is `false` for one that is wired or that you have used, but that isn't there now.
- `playing` says that something plays and this speaker gets its share.

### `POST /speakers/discover`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Deprecated, does nothing. Network speakers join by themselves and appear in `GET /speakers`. The route stays so that
existing clients don't get an error.

| Answer | Meaning |
| --- | --- |
| `202` | Accepted; nothing is started. No body. |

<!-- By hand from here -->

### `GET /speakers/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

One speaker on the network.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The id of the speaker's output, such as `rtp:kitchen` |

| Answer | Meaning |
| --- | --- |
| `200` | The speaker |
| `404` | No such speaker |

<!-- By hand from here -->

### `DELETE /speakers/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Deprecated, always refused. A speaker is listed for as long as it is on the network or wired. The route stays so that
existing clients get the reason.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The id of the speaker's output, such as `rtp:kitchen` |

| Answer | Meaning |
| --- | --- |
| `404` | No such speaker |
| `409` | It is there, and the message says how it leaves the list |

<!-- By hand from here -->

### `GET /speakers/{id}/stats`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

How the output to a speaker is doing.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The id of the speaker's output, such as `rtp:kitchen` |

| Answer | Meaning |
| --- | --- |
| `200` | As in `active` of `GET /sinks/active` |
| `404` | No such speaker |
| `409` | Its output isn't open, as nothing was played on it |

<!-- By hand from here -->

The fields are those of `active` in [`GET /sinks/active`](#get-sinksactive).

## Layout configuration

A layout is a list of 1 to 64 speakers. Each one has:

| Field | Meaning |
|---|---|
| `id` | You choose it, and it never changes: 1 to 64 letters, digits, `-`, `_` or `.`, starting with a letter or digit. Wiring, calibration and meters go by it |
| `name` | The name to show. The `id` if left out |
| `label` | The place in the words of ITU-R BS.2051: `M+030` (at ear height, 30° to the left), `U-045` (above, 45° to the right), `T+000` (overhead), `B+000` (below), `LFE1` to `LFE4`. Each one once in a layout |
| `kind` | `full_range` or `subwoofer`. A speaker labelled `LFE…` is a subwoofer |
| `azimuth` | From straight ahead, −180 to 180, positive to the right. BS.2051 counts the other way: `M+030` is at −30 |
| `elevation` | −90 to 90, positive up |
| `distance` | Metres from where you listen, above 0 and at most 100 |
| `max_spl_db`, `latency` | The loudest it can play, 110 if left out, and a fixed delay of its own in seconds |

A speaker needs an `azimuth` or a `label`. With only a label it is put at the label's usual place: ear height is 0° up,
above 30°, overhead 90°, below −30°.

### `GET /layout`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get current layout.

| Answer | Meaning |
| --- | --- |
| `200` | Current layout |
| `404` | No layout configured |

<!-- By hand from here -->

```json
{
  "name": "5.1",
  "based_on": "5.1",
  "speakers": [
    {
      "id": "FL",
      "name": "Front left",
      "label": "M+030",
      "kind": "full_range",
      "azimuth": -30.0,
      "elevation": 0.0,
      "distance": 1.0,
      "max_spl_db": 110.0,
      "latency": 0.0,
      "role": "FrontLeft",
      "position": { "x": -0.5, "y": 0.8660254, "z": 0.0 }
    }
  ]
}
```

`role` and `position` (metres to the right, to the front and up) are worked out from the other fields, for older
clients.

### `POST /layout`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Set speaker layout. From a preset, or from your own speakers (1 to 64). Routes are keyed by speaker id, so renaming,
moving or relabelling a speaker keeps its routes; routes for ids no longer in the layout are dropped. The v0.1 shape
(`speaker_id` instead of `id`) is still accepted.

| Send | Value | Meaning |
| --- | --- | --- |
| `preset` | text | Use this preset, by an id or alias from `GET /layouts/presets`; with `speakers`, the same as `based_on` |
| `name` | text | Layout name (defaults to the preset name, or "custom") |
| `based_on` | text | Preset the speakers started from |
| `speakers` | list, at most 64 |  |
| `speakers[].id` | text |  |
| `speakers[].speaker_id` | text | v0.1 spelling of `id` |
| `speakers[].name` | text |  |
| `speakers[].label` | text |  |
| `speakers[].kind` | `full_range` or `subwoofer` |  |
| `speakers[].azimuth` | number |  |
| `speakers[].elevation` | number, default 0 |  |
| `speakers[].distance` | number, default 1 |  |
| `speakers[].max_spl_db` | number |  |
| `speakers[].latency` | number, default 0 | Seconds |

| Answer | Meaning |
| --- | --- |
| `200` | The new layout |
| `400` | Unknown preset or invalid layout (the message says why); nothing changed |
| `409` | A calibration is running; nothing changed |

<!-- By hand from here -->

A preset, by an id or alias from [`GET /layouts/presets`](#get-layoutspresets):

```json
{ "preset": "5.1" }
```

Or your own speakers:

```json
{
  "name": "Living room",
  "based_on": "5.1",
  "speakers": [
    { "id": "left", "name": "Bookshelf left", "label": "M+030", "azimuth": -28.0, "distance": 2.6 },
    { "id": "right", "name": "Bookshelf right", "label": "M-030", "azimuth": 31.0, "distance": 2.5 },
    { "id": "sub", "label": "LFE1", "distance": 2.8 },
    { "id": "kitchen", "name": "Kitchen", "azimuth": 135.0, "distance": 5.5 }
  ]
}
```

The answer is the new layout, as `GET /layout` gives it. It isn't a [saved layout](#saved-layouts), so none is active
afterwards. The same place has the same id in every preset (`FL`, `C`, `LFE`, `TFL`), so wiring survives a change from
one to another.

### `GET /layouts/presets`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Ready-made layouts and their groups. Any `id` or alias here works as the `preset` of `POST /layout` and `POST
/layouts`. The list is the same for as long as the daemon runs.

<!-- By hand from here -->

```json
{
  "groups": [
    { "id": "small-rooms", "name": "Small rooms", "description": "One to six speakers for a desk, a bedroom or a TV." }
  ],
  "presets": [
    {
      "id": "5.1.4",
      "name": "5.1.4",
      "aliases": ["4+5+0"],
      "groups": ["iamf", "bs2051"],
      "source": "BS.2051 sound system D (4+5+0)",
      "speakers": [{ "id": "FL", "name": "Front left", "…": "as in GET /layout" }]
    }
  ]
}
```

A preset can be in several groups. [Preset layouts](../room/preset-layouts.mdx) says what each one is for.

## Saved layouts

Layouts with a name, to switch between. The *active* one is the saved layout in use. How wiring follows a switch is in
[Saved layouts](../room/saved-layouts.md).

### `GET /layouts`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Saved layouts and which one is active.

<!-- By hand from here -->

```json
{
  "active": "living-room",
  "layouts": [
    { "id": "living-room", "name": "Living room", "based_on": "5.1", "speaker_count": 6, "active": true },
    { "id": "desk", "name": "Desk", "based_on": "stereo", "speaker_count": 2, "active": false }
  ]
}
```

### `POST /layouts`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Save a layout. A copy of a preset, your own speakers, or, with neither, the layout in use (which becomes the active
one). Otherwise what plays does not change.

| Send | Value | Meaning |
| --- | --- | --- |
| the body | as for `POST /layout` |  |

| Answer | Meaning |
| --- | --- |
| `201` | The saved layout |
| `400` | Unknown preset or invalid layout |
| `409` | No layout is in use to save, or 100 are saved already |

<!-- By hand from here -->

A copy of a preset, to change later:

```json
{ "preset": "5.1", "name": "Living room" }
```

The answer is the layout as in `GET /layout`, with its `id`, made from the name, and `active`.

### `GET /layouts/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

One saved layout.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The saved layout's id |

| Answer | Meaning |
| --- | --- |
| `200` | The saved layout |
| `404` | No saved layout with this id |

<!-- By hand from here -->

### `PUT /layouts/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Change or rename a saved layout. `speakers` (or a `preset`) replaces the speakers; a `name` alone renames the layout.
A change to the active layout applies at once.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The saved layout's id |
| the body | as for `POST /layout` |  |

| Answer | Meaning |
| --- | --- |
| `200` | The changed layout |
| `400` | Invalid layout; nothing changed |
| `404` | No saved layout with this id |
| `409` | The active layout cannot change now (a calibration runs, or an output cannot open) |

<!-- By hand from here -->

The body may be what `GET /layouts/{id}` gave you, edited. For the active layout the answer has the same extra fields as
[`activate`](#post-layoutsidactivate).

### `DELETE /layouts/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Delete a saved layout. Deleting the active layout changes nothing that plays.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The saved layout's id |

| Answer | Meaning |
| --- | --- |
| `204` | Deleted. No body. |
| `404` | No saved layout with this id |

<!-- By hand from here -->

### `POST /layouts/{id}/activate`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Play on a saved layout. Speakers whose ids match keep their routes; the others get the routes they had when this
layout was last in use. While audio plays, the sound fades out and in again instead of clicking.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The saved layout's id |

| Answer | Meaning |
| --- | --- |
| `200` | The layout now in use, with routing_mode and needs_wiring |
| `404` | No saved layout with this id |
| `409` | A calibration runs, or an output cannot open; the old layout plays on |

<!-- By hand from here -->

The answer is the layout, and with it:

```json
{ "active": true, "routing_mode": "manual", "needs_wiring": ["SR"] }
```

`needs_wiring` has the speakers that stay silent until you [wire them](#post-routing), those whose output is missing
right now included.

### `GET /layouts/{id}/export`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

A saved layout as a file.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The saved layout's id |

| Answer | Meaning |
| --- | --- |
| `200` | The file, as an attachment |
| `404` | No saved layout with this id |

<!-- By hand from here -->

The file is named `<id>.layout.json`. [Saved layouts](../room/saved-layouts.md#the-file) describes what is in it.

### `POST /layouts/import`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Save the layout in an exported file. Always adds a saved layout; what plays does not change.

| Send | Value | Meaning |
| --- | --- | --- |
| `format` (required) | `audio-ninja-layout` |  |
| `version` (required) | whole number |  |
| `layout` (required) | object |  |
| `layout.name` (required) | text |  |
| `layout.based_on` | text |  |
| `layout.speakers` (required) | list, at most 64 |  |
| `layout.speakers[].id` (required) | text |  |
| `layout.speakers[].name` | text |  |
| `layout.speakers[].label` | text |  |
| `layout.speakers[].kind` | `full_range` or `subwoofer` |  |
| `layout.speakers[].azimuth` | number |  |
| `layout.speakers[].elevation` | number |  |
| `layout.speakers[].distance` | number |  |
| `layout.speakers[].max_spl_db` | number |  |
| `layout.speakers[].latency` | number |  |

| Answer | Meaning |
| --- | --- |
| `201` | The saved layout |
| `400` | Not a layout file, a file from a newer version, or an invalid layout |
| `409` | 100 layouts are saved already |

<!-- By hand from here -->

Send the exported file as the body. The layout gets a new id if its own is taken.

## Seats

What it does and what it can't is in [Centre the sound on your seat](../room/follow-the-listener.md).

### `GET /seats`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Where the listener sits, and the saved seats. Places are in metres from the main seat, which is where the layout's
distances and the calibration start. Saved seats are those of the layout in use. `speakers` has what the seat in use
adds to each speaker's own delay and level.

<!-- By hand from here -->

```json
{
  "available": true,
  "distances_set": true,
  "current": { "right_m": -1.2, "front_m": 0.3, "id": "armchair" },
  "saved": [{ "id": "armchair", "name": "Armchair", "right_m": -1.2, "front_m": 0.3 }],
  "speakers": [
    { "speaker_id": "FL", "distance_m": 1.87, "delay_ms": 3.54, "gain_db": -4.35 },
    { "speaker_id": "FR", "distance_m": 3.08, "delay_ms": 0.0, "gain_db": 0.0 }
  ]
}
```

| Field | Meaning |
|---|---|
| `available` | `false` without a layout: then there are no seats |
| `distances_set` | `false` while every speaker is 1 m away, as in the ready-made layouts. What changes goes by the distances |
| `current` | Where the sound is centred. `id` is `main`, a saved seat's, or `null` for a place that isn't saved |
| `saved` | The seats saved in this layout |
| `speakers` | For each speaker that plays: how far it is from the seat, and what comes on top of its own delay and level. Empty at the main seat |

### `POST /seats/current`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Centre the sound on a seat (saved). Give the `id` of a saved seat or `main`, or a place. The room's speakers get other
delays and levels, and surrounds and heights are panned anew. The wiring and a calibration stay as they are, and
headphones, stereo zones and test tones don't change. While audio plays, the change fades in within 50 ms or so,
without a click. Another layout starts at its main seat.

| Send | Value | Meaning |
| --- | --- | --- |
| `id` | text |  |
| `right_m` | number | Metres to the right of the main seat; negative to the left |
| `front_m` | number | Metres from the main seat towards the front; negative to the back |

| Answer | Meaning |
| --- | --- |
| `200` | The seats now |
| `400` | Neither or both of an id and a place, half a place, or more than 10 m away |
| `404` | The layout in use has no such seat |
| `409` | No layout is set |

<!-- By hand from here -->

The answer is that of `GET /seats`.

### `POST /seats`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Save a seat. Without a place it saves the one in use. It belongs to the saved layout in use, or to the layout in use
while that is not saved. Nothing that plays changes.

| Send | Value | Meaning |
| --- | --- | --- |
| `name` (required) | text, at most 40 characters |  |
| `right_m` | number | Metres to the right of the main seat; negative to the left |
| `front_m` | number | Metres from the main seat towards the front; negative to the back |

| Answer | Meaning |
| --- | --- |
| `201` | Saved |
| `400` | No name or one that is too long, half a place, more than 10 m away, or the main seat |
| `409` | No layout is set, the name is taken, or 64 seats are saved already |

<!-- By hand from here -->

```json
{ "name": "Armchair", "right_m": -1.2, "front_m": 0.3 }
```

### `PUT /seats/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Rename or move a saved seat. What is left out stays. If it is the seat in use, the sound moves with it.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text |  |
| `name` | text, at most 40 characters |  |
| `right_m` | number | Metres to the right of the main seat; negative to the left |
| `front_m` | number | Metres from the main seat towards the front; negative to the back |

| Answer | Meaning |
| --- | --- |
| `200` | The seats now |
| `400` | A name or a place that is not allowed |
| `404` | The layout in use has no such seat |
| `409` | Another seat has that name |

<!-- By hand from here -->

### `DELETE /seats/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Remove a saved seat. The sound stays centred where it is.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text |  |

| Answer | Meaning |
| --- | --- |
| `204` | Removed. No body. |
| `404` | The layout in use has no such seat |

<!-- By hand from here -->

## Transport control

### `POST /transport/load-file`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Load audio file for playback.

| Send | Value | Meaning |
| --- | --- | --- |
| `file_path` (required) | text |  |
| `mix_presentation_id` | whole number, or `null` | IAMF: the mix to play, instead of the one that fits the speakers best |

| Answer | Meaning |
| --- | --- |
| `200` | File loaded successfully |
| `400` | File missing or not a supported format (WAV, FLAC, MP3, AAC-LC, Vorbis, Opus, ALAC, IAMF; IAMF with AAC-LC audio is refused), or no such mix presentation |

<!-- By hand from here -->

```json
{ "file_path": "/home/you/Music/song.flac" }
```

The path is on the daemon's computer. The kind of file is found out from its contents, and
[Audio formats](../listen/formats.md) lists what can be played. The answer:

```json
{
  "success": true,
  "file": "/home/you/Music/song.flac",
  "status": "loaded",
  "sample_rate": 48000,
  "channels": 6,
  "channel_labels": ["M+030", "M-030", "M+000", "LFE1", "M+110", "M-110"],
  "total_frames": 14400000,
  "codec": "flac",
  "iamf": null
}
```

`channel_labels` says where each channel belongs, and it plays on [the speakers there](../room/any-mix.md). It is empty
when a file has a number of channels without a usual meaning.

For an IAMF file, `channels` and `channel_labels` are what the file is rendered to for your speakers, and `iamf` says
how:

```json
{
  "layout": "7.1.4",
  "mix_presentation_id": 11,
  "loudness_lkfs": -17.0,
  "mix_presentations": [
    { "id": 11, "names": [{ "language": "en-us", "name": "Film" }] },
    { "id": 12, "names": [{ "language": "en-us", "name": "Commentary" }] }
  ]
}
```

It changes with your layout: see [IAMF](../processing/iamf.md#fitted-to-your-speakers).

### `POST /transport/load-url`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Play an HTTP(S) or Icecast stream, or an audio file over HTTP. Returns once the buffer has filled. A dropped
connection is retried (0.5 s doubling to 8 s, five attempts in a row); a stream with a Content-Length ends at its end.
Then call /transport/play.

The address may be that of a playlist (.m3u, .m3u8 or .pls). The first address in it that answers is played, and the
stream keeps the address you gave. HLS isn't supported.

| Send | Value | Meaning |
| --- | --- | --- |
| `url` (required) | text | http or https only |
| `buffer_ms` | whole number, 200 to 30000, default 2000 | Audio buffered before playing, and again after the buffer runs dry |

| Answer | Meaning |
| --- | --- |
| `200` | Stream loaded |
| `400` | Not an http/https URL, or buffer_ms out of range |
| `502` | The server can't be reached, answers with an error, or sends something that isn't audio |

<!-- By hand from here -->

```json
{ "url": "https://radio.example/stream.mp3", "buffer_ms": 2000 }
```

The answer:

```json
{
  "success": true,
  "status": "loaded",
  "url": "https://radio.example/stream.mp3",
  "sample_rate": 44100,
  "channels": 2,
  "channel_labels": ["M+030", "M-030"],
  "codec": "mp3",
  "stream": {
    "url": "https://radio.example/stream.mp3",
    "state": "buffering",
    "station": "Example FM",
    "title": "Artist - Song",
    "codec": "mp3",
    "buffered_ms": 2010,
    "buffer_ms": 2000,
    "reconnects": 0,
    "underruns": 0,
    "last_error": null
  }
}
```

A stream can't seek. Some files that play from disk don't play from an address: IAMF, and `.m4a` or `.mp4` files with their
index at the end ([which formats play](../listen/formats.md)). More is in
[Internet radio](../listen/streams-and-queue.md).

### `GET /input/system`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Whether what the computer plays can be captured, and how. To play it, call /transport/load-input with the device
`system`.

<!-- By hand from here -->

```json
{
  "available": true,
  "method": "virtual_output",
  "device": "Audio Ninja",
  "guidance": "While it plays, this computer has an output called “Audio Ninja”. …"
}
```

| `method` | How it is captured |
|---|---|
| `virtual_output` | An output of Audio Ninja's own, there while it is captured (Linux) |
| `loopback` | What the default output plays, which goes on playing (Windows) |
| `virtual_device` | A virtual device that is installed, such as BlackHole (macOS) |
| `null` | Not at all, and `guidance` says why |

See [Live input](../listen/live-input.md#what-the-computer-plays).

### `POST /input/noise-reduction`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Take background noise out of a microphone or line in. Saved for that input. If it plays now, the change is heard at
once. `light` (RNNoise) takes out steady noise and leaves most music alone. `strong` (DeepFilterNet 3) leaves only
voices: it takes music out as well. What it costs is in `live.noise_reduction` of `GET /transport/playback-status`.

| Send | Value | Meaning |
| --- | --- | --- |
| `device` | text | An id or name from /input/devices; otherwise the input that plays |
| `level` (required) | `off`, `light` or `strong` | How much background noise is taken out of an input |

| Answer | Meaning |
| --- | --- |
| `200` | Saved |
| `400` | What the computer plays has no background noise |
| `404` | No such input |
| `409` | No device was named, and no input plays |

<!-- By hand from here -->

See [Clean up a noisy input](../sound/clean-live-input.md).

### `POST /transport/load-input`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Play a live input (line in, a microphone, or what the computer plays).

| Send | Value | Meaning |
| --- | --- | --- |
| `device` | text | An id or name from /input/devices; `system` is what the computer plays (see /input/system). Otherwise the selected input, else the default |
| `sample_rate` | whole number | Capture rate; otherwise 48000, else 44100 |

| Answer | Meaning |
| --- | --- |
| `200` | Live input loaded; call /transport/play to start |
| `400` | Unknown device, it cannot record at the rate, or Audio Ninja plays on the output it would capture |

<!-- By hand from here -->

```json
{ "device": "system" }
```

The answer:

```json
{
  "success": true,
  "status": "loaded",
  "device": "Monitor of Built-in Audio",
  "sample_rate": 48000,
  "channels": 2,
  "latency_ms": 30
}
```

`latency_ms` is held between the input and the outputs, whose own delay comes on top. While an input plays, seeking is
refused, and `GET /transport/playback-status` has a `live` object with `device`, `backlog_ms`, `overruns`, `underflows`,
`slipped_frames` and `error`. An input and the outputs have clocks of their own, so single frames are dropped or
repeated (`slipped_frames`) to keep the delay steady.

### `GET /input/devices`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

List all input devices.

<!-- By hand from here -->

```json
[
  {
    "id": "system", "name": "System Audio Loopback", "device_type": "loopback",
    "max_channels": 2, "available": false
  },
  { "id": "input_0", "name": "UMIK-1", "device_type": "usb-audio", "max_channels": 1, "available": true }
]
```

The first entry is what the computer plays. Give the other calls the `id` or the `name`. Keep the name if you store it:
the numbers move when a device is plugged in or out. Of several devices with the same name, the second is listed with
`#2` at the end, the third with `#3`. `max_channels` is the most the device offers; a Linux sound server
offers 32, whatever the device has.

### `POST /input/select`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Select input source.

| Send | Value | Meaning |
| --- | --- | --- |
| `source_id` (required) | text | An id or name from `GET /input/devices` |

| Answer | Meaning |
| --- | --- |
| `200` | Input source selected |
| `404` | Input source not found |

<!-- By hand from here -->

An `id` or `name` from [`GET /input/devices`](#get-inputdevices). It becomes the default of `POST /transport/load-input`,
and plays nothing by itself.

### `GET /input/status`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get current input status.

<!-- By hand from here -->

What `POST /input/select` chose:

```json
{ "active": true, "source_type": "system", "device": "System Audio Loopback" }
```

### `POST /transport/play`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Start or resume playback (restarts from the top after the end).

| Answer | Meaning |
| --- | --- |
| `200` | Playback started. No body. |
| `409` | No file loaded, or the output device cannot open at the file's sample rate |

<!-- By hand from here -->

### `POST /transport/pause`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Pause playback.

| Answer | Meaning |
| --- | --- |
| `200` | Playback paused. No body. |

<!-- By hand from here -->

### `POST /transport/stop`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Stop playback and rewind to the start.

| Answer | Meaning |
| --- | --- |
| `200` | Playback stopped. No body. |

<!-- By hand from here -->

### `POST /transport/seek`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Seek to position in loaded file.

| Send | Value | Meaning |
| --- | --- | --- |
| `position` (required) | whole number | Target position in frames (clamped to the file length) |

| Answer | Meaning |
| --- | --- |
| `200` | Seek successful. No body. |
| `400` | No file loaded or invalid position |

<!-- By hand from here -->

```json
{ "position": 1440000 }
```

### `GET /transport/status`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get transport status.

<!-- By hand from here -->

```json
{ "state": "Playing", "file": "/home/you/Music/song.flac", "live": null }
```

`state` is `Stopped`, `Playing` or `Paused`.

### `GET /transport/playback-status`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get playback status.

<!-- By hand from here -->

```json
{
  "mode": "FilePlayback",
  "file": "/home/you/Music/song.flac",
  "live": null,
  "stream": null,
  "position": 480000,
  "total_samples": 14400000,
  "sample_rate": 48000,
  "channels": 6,
  "iamf": null,
  "transport_state": "Playing",
  "underruns": 0,
  "output": "null:8, http:kitchen",
  "timeline_error_ms": 0.02,
  "last_error": null
}
```

- At most one of `file`, `live` and `stream` is set. `stream` is as in the answer of `load-url`, and its `state` is
  `connecting`, `buffering`, `playing`, `reconnecting`, `ended` or `failed`.
- `position` is what the output has really played, so it follows what you hear.
- `last_error` is the last thing that went wrong with playing, such as a file that can't be read or an output that
  failed. A request that was only refused isn't kept. Loading something clears it.
- `mode` is `LiveStream` for a live input, a web address or a receiver, and otherwise `FilePlayback`.

### `POST /transport/mode`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Deprecated, changes nothing. The mode in `GET /transport/playback-status` follows what is loaded. This answers whether
it is the one you name, and stays so that existing clients get the reason when it isn't.

| Send | Value | Meaning |
| --- | --- | --- |
| `mode` (required) | `file` or `stream` |  |

| Answer | Meaning |
| --- | --- |
| `200` | It is this mode already |
| `400` | Invalid mode |
| `409` | It is another mode; the message says what to load |

<!-- By hand from here -->

To change the mode, load something else: [`load-file`](#post-transportload-file), [`load-input`](#post-transportload-input)
or [`load-url`](#post-transportload-url).

## Processing

### `GET /processing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get processing chain settings.

<!-- By hand from here -->

```json
{
  "loudness": null,
  "drc": null,
  "headroom_db": 3.0,
  "binaural": false,
  "ears": "measured",
  "volume_db": 0.0,
  "spread": "front"
}
```

Sound goes through these in order: dynamic range, loudness, headphones, placing the channels on the speakers, limiter,
volume, and then [bass management](#bass-management).

### `POST /processing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Replace processing settings (omitted fields take defaults).

| Send | Value | Meaning |
| --- | --- | --- |
| `loudness` | `television`, `streaming_music`, `film_theatrical` or `film_home`, or object | Loudness normalization target, or null to disable |
| `drc` | `speech`, `music`, `cinema` or `null` |  |
| `headroom_db` | number, 0.1 to 20, default 3 |  |
| `binaural` | `true` or `false`, default `false` |  |
| `ears` | `measured`, `own` or `model`, default `measured` | Whose ears headphones play for, also on network speakers that ask for a headphone mix: the measured ones that are included, your own from a SOFA file, or none (a formula for a head like a ball). |
| `volume_db` | number, −80 to 0, default 0 | Playback volume after the limiter; -80 is silent. Not applied to the test tone or calibration. |
| `spread` | `front` or `fill`, default `front` | Whether stereo and mono content plays on the front speakers only, or on every speaker at the same total energy. |
| `tone` | object | Bass, treble and equalizer, to the listener's taste, for everything that plays. What calibration corrects for the room is in the routes (`peq`), and neither changes the other. |
| `tone.enabled` | `true` or `false`, default `true` | Off leaves the sound alone and keeps the other settings. |
| `tone.bass_db` | number, −12 to 12, default 0 | Gain of the lowest notes, in dB. It is half of that at 150 Hz. |
| `tone.treble_db` | number, −12 to 12, default 0 | Gain of the highest notes, in dB. It is half of that at 5 kHz. |
| `tone.equalizer_db` | list of number, −12 to 12, at most 10 | Gain in dB at 31, 62, 125, 250 and 500 Hz and 1, 2, 4, 8 and 16 kHz, in this order. Flat if omitted. |

| Answer | Meaning |
| --- | --- |
| `200` | Settings applied |
| `400` | A value is out of range, or `ears` is `own` and none were loaded |

<!-- By hand from here -->

```json
{ "loudness": "streaming_music", "drc": "music", "volume_db": -12.0, "spread": "fill" }
```

Send `volume_db` every time: without it the volume goes to full. The answer has all settings as they are now, and they
hold at once.

- `loudness` aims at −23 LUFS for `television`, −14 for `streaming_music`, −27 for `film_theatrical` and −20 for
  `film_home`. Your own target, −40 to 0, is `{ "custom": { "lufs": -16.0 } }`.
- `binaural` is for headphones, and `spread` is explained in
  [Any mix on any room](../room/any-mix.md#stereo-in-a-surround-room).

`ears` is whose ears headphones play for, here and on network speakers that ask for a headphone mix. `own` is refused
with `400` until [ears are loaded](#post-processingears).

### `GET /processing/ears`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The ears that headphones can play for. Which of them are used is `ears` in the processing settings.

<!-- By hand from here -->

```json
{
  "measured": {
    "name": "KEMAR dummy head (MIT, 1994)",
    "license": "Copyright 1994 by the MIT Media Laboratory. Free with no restrictions on use, provided the authors are cited.",
    "directions": 710,
    "lowest": -40.0,
    "highest": 90.0
  },
  "own": null
}
```

`own` looks the same once ears are loaded. `license` is what the file says about itself.

### `POST /processing/ears`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Load ears of your own from a SOFA file, and use them. The body is the file itself, not a form, and at most 64 MB. It
needs impulse responses (`DataType` `FIR`) for two ears from at least 8 directions, such as the convention
`SimpleFreeFieldHRIR` has. They take the place of ones that were loaded before, and `ears` in the processing settings
becomes `own`. A large file takes some seconds.

| Send | Value | Meaning |
| --- | --- | --- |
| `?name` | text | The file's name, to show for a file that doesn't say what it is |
| the body | `application/octet-stream` |  |

| Answer | Meaning |
| --- | --- |
| `200` | Loaded, and in use |
| `413` | The file is larger than 64 MB |
| `422` | Not a SOFA file, or one without usable ears; `error` says why |

<!-- By hand from here -->

```bash
curl --data-binary @my-ears.sofa -H "Content-Type: application/octet-stream" \
  "http://localhost:8080/api/v1/processing/ears?name=my-ears.sofa"
```

It answers like `GET`. Only what playing needs is kept of the file: see
[how the headphone sound is made](../sound/headphone-model.md).

### `DELETE /processing/ears`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Forget the ears that were loaded. If they are in use, the included ones are used from then on.

<!-- By hand from here -->

## Bass management

What it does and how to choose is in [Bass management](../room/bass-management.md).

### `GET /bass`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Bass management of the layout in use. Which speakers are small, their crossovers, the LFE gain, the subwoofers, and
which speakers play the bass right now.

<!-- By hand from here -->

```json
{
  "lfe_gain_db": 10.0,
  "speakers": [
    { "id": "FL", "name": "Front left", "size": "large", "crossover_hz": 80.0, "crossed_over": false },
    { "id": "SL", "name": "Side left", "size": "small", "crossover_hz": 100.0, "crossed_over": true }
  ],
  "subwoofers": [
    {
      "id": "LFE", "name": "Subwoofer", "level_db": -3.0, "delay_ms": 4.5,
      "levels": { "peak_db": -18.2, "rms_db": -24.1, "clipped": false }
    }
  ],
  "plays_on": ["LFE"],
  "other_speakers": []
}
```

| Field | Meaning |
|---|---|
| `speakers` | The main speakers of the layout in use. `crossed_over` is true while the bass of a small one goes elsewhere |
| `subwoofers` | `level_db` and `delay_ms` are the trim and delay of its [wiring](#post-routing), or `null` while it isn't wired. `levels` is `null` while nothing is measured |
| `plays_on` | The speakers that play the bass right now: the subwoofers with an output, or without one the large front speakers. Empty while nothing is loaded, without a layout, and for headphones |
| `other_speakers` | Settings of speakers that are only in other layouts |

### `POST /bass`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Change bass management (saved). What is left out stays as it is. Settings go by speaker id, as wiring does, so they
hold for that speaker in every layout. A change while audio plays does not click.

| Send | Value | Meaning |
| --- | --- | --- |
| `lfe_gain_db` | number, −20 to 15, default 10 | Gain of the LFE channel in dB. It is recorded 10 dB low, so 10 is standard. Use 0 when an AV receiver after Audio Ninja adds it. |
| `speakers` | list |  |
| `speakers[].id` (required) | text | A main speaker of the layout in use or of a saved one |
| `speakers[].size` | `large` or `small`, default `large` | A small speaker's bass below its crossover goes to the subwoofers |
| `speakers[].crossover_hz` | number, 40 to 250, default 80 | Hz; used while the speaker is small |

| Answer | Meaning |
| --- | --- |
| `200` | The settings now |
| `400` | A value out of range, an unknown speaker, or a subwoofer among the speakers |

<!-- By hand from here -->

```json
{ "speakers": [{ "id": "SL", "size": "small", "crossover_hz": 100 }, { "id": "SR", "size": "small" }] }
```

The answer is that of `GET /bass`.

### `GET /room-noise`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Playing louder while the room is noisy. The settings, and what a microphone in the room hears now. What is played is
taken out of that first. Only levels are worked out; no sound is kept. The microphone is open only while it is on and
something plays.

<!-- By hand from here -->

```json
{
  "enabled": true,
  "input_device": "USB Mic",
  "lift": "everything",
  "most_db": 6.0,
  "status": {
    "state": "listening",
    "problem": null,
    "listening_to": "USB Mic",
    "noise_risen_db": 18.4,
    "music_above_noise_db": 4.1,
    "boost_db": 5.2,
    "at_full_volume": false
  }
}
```

| Field | Meaning |
|---|---|
| `input_device` | The microphone that was chosen. Without it, the system's default is used |
| `status.state` | `off`; `waiting` while nothing plays; `learning` how the room sounds; `listening`; `unavailable`, and `problem` says why |
| `status.noise_risen_db` | How much louder the noise is than the quietest since it was turned on |
| `status.music_above_noise_db` | How far what plays is above the noise, without the boost. From 12 on nothing is added, and `noise_risen_db` can be partly music |
| `status.boost_db` | How much louder it plays now |

See [Stay audible over room noise](../sound/room-noise.md).

### `POST /room-noise`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Change playing louder while the room is noisy (saved). What is left out stays as it is. How quiet the room can be is
learnt from when it was turned on, so turn it on in a quiet moment.

| Send | Value | Meaning |
| --- | --- | --- |
| `enabled` | `true` or `false` |  |
| `input_device` | text | A microphone's id or name from `GET /input/devices`; an empty one is the system's default |
| `lift` | `everything` or `voices` | What gets louder; `voices` is the band around 2 kHz that makes speech clear |
| `most_db` | number, 3 to 12 |  |

| Answer | Meaning |
| --- | --- |
| `200` | The settings now |
| `400` | A value out of range, or an input that carries what the computer plays |
| `404` | No such input |

<!-- By hand from here -->

```json
{ "enabled": true, "lift": "voices", "most_db": 4 }
```

The answer is that of `GET /room-noise`.

### `GET /anti-noise`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Less of a steady low hum at the seat, and how it goes. Experimental. Only builds with the `anc` feature have it:
`available` says whether this one does.

<!-- By hand from here -->

```json
{
  "available": true,
  "unavailable": null,
  "enabled": true,
  "input_device": "USB Mic",
  "status": {
    "state": "cancelling",
    "problem": null,
    "stopped": null,
    "listening_to": "USB Mic",
    "tones": [{ "hz": 59.98, "quieter_db": 18.2 }],
    "speakers": ["Subwoofer"]
  }
}
```

`stopped` says why it stopped itself last. See [Cancel hum at your seat](../sound/anti-noise.md).

### `POST /anti-noise`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Play the opposite of a hum, or stop that. A microphone at the seat looks for steady tones of 30 to 200 Hz while
nothing plays, and the speakers on wired outputs of this computer play their opposite. What is left out stays as it
is. Turning it on while it is on starts it afresh. Only the microphone is saved: it is off whenever the daemon starts.

| Send | Value | Meaning |
| --- | --- | --- |
| `enabled` | `true` or `false` |  |
| `input_device` | text | The microphone at the seat, by an `id` or `name` from `GET /input/devices`. Empty for the system's default |

| Answer | Meaning |
| --- | --- |
| `200` | The new state |
| `400` | The input is what the computer plays, not a microphone |
| `404` | No such input |
| `409` | This build doesn't have it |

<!-- By hand from here -->

The answer is that of `GET /anti-noise`.

## Now playing

### `GET /now-playing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Title, artist, album and cover of what is loaded. From a file's tags, a station's titles, or what a phone, an app or a
server says it sends. The `now_playing` event carries the same.

<!-- By hand from here -->

```json
{
  "kind": "file",
  "title": "Low Water",
  "artist": "The Lowlands",
  "album": "Tidal Lines",
  "artwork": {
    "id": "5f1d7a84db61f2c0",
    "url": "/api/v1/now-playing/artwork?id=5f1d7a84db61f2c0",
    "content_type": "image/jpeg"
  }
}
```

`kind` is `file`, `stream`, `input` or `receiver`. While something is loaded there is always a `title`: when nothing
names the track, it is the name of the file, the station or the input. A title given in the [play queue](#play-queue)
goes first.

| From | Title, artist, album | Cover |
|---|---|---|
| Files | The tags, not for IAMF | In FLAC, MP3, M4A and Ogg files |
| Internet radio | The station's titles, or the tags in the audio | No |
| DLNA | From the app, or the tags in the audio | From the address the app gives, or in the audio |
| AirPlay, Sendspin | From the sender | From the sender |
| Snapcast, live inputs | No | No |

### `GET /now-playing/artwork`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The cover of what is loaded. A JPEG, PNG or WebP picture of at most 8 MiB and 5000 pixels a side. `artwork.url` in
`/now-playing` is this address with the picture's id.

| Send | Value | Meaning |
| --- | --- | --- |
| `?id` | text | The picture meant. Once another one plays, the answer is `404`. |

| Answer | Meaning |
| --- | --- |
| `200` | The picture |
| `404` | No cover, or not this one any more |

<!-- By hand from here -->

It needs the token like everything else, so a web page has to fetch it with the header, and can't put it in an `<img>`.
With `?id` the answer never changes, and may be kept.

## Calibration

How to measure a room is in [Calibration](../room/calibration.md). While it runs, the trim, delay and EQ of the wiring
are left out, so that the bare speakers are measured.

### `POST /calibration/start`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Measure the speakers with a microphone. Listens to the room for 2 s, then plays a log sweep `repeats` times, on each
speaker in turn (then once on the first again, to correct for clock drift between microphone and outputs) while
recording from an input device, with the routes' trim, delay and EQ bypassed. Sweeps spoiled by a sudden noise are
left out, the others averaged. Stops early, with an `error` and maybe a `louder_db`, when the room is too noisy. Runs
in the background; poll /calibration/status.

| Send | Value | Meaning |
| --- | --- | --- |
| `speakers` | list of text | Speakers to measure, in order; every layout speaker by default |
| `input_device` | text | An id from /input/devices (input_N) or a device name; the default input otherwise |
| `sweep_seconds` | number, 1 to 10, default 3 |  |
| `level_db` | number, −40 to −3, default −12 | Sweep level in dBFS |
| `repeats` | whole number, 1 to 5, default 3 | Sweeps of each speaker, to average. Leaving out a spoiled one takes at least 3 |

| Answer | Meaning |
| --- | --- |
| `202` | Calibration started |
| `400` | Unknown or repeated speaker, a value out of range, or more than 10 minutes of sweeps |
| `409` | No layout, playback running, or a calibration already running |

<!-- By hand from here -->

```json
{ "speakers": ["FL", "FR", "C", "LFE"], "input_device": "input_0", "level_db": -12, "repeats": 3 }
```

The microphone has to record at the sample rate of the outputs. The answer is that of `GET /calibration/status`.

### `GET /calibration/microphone`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Offer a phone's microphone for a calibration. Upgrades to a WebSocket (send the usual `Upgrade: websocket` headers),
which the Android app opens. The phone sends `{"type": "hello", "id": "phone-1a2b3c4d", "name": "Pixel"}` and is
answered `{"type": "ready"}`. From then on, its id is an `input_device` for `/calibration/start`, until it
disconnects.

When a run begins, the daemon sends `{"type": "record", "run": 1, "sample_rate": 48000}`, and at its end `{"type":
"stop", "run": 1}`. The phone answers the first with `{"type": "recording", "run": 1, "processed": false, "response":
[[1000, 0]]}` (`response`: how the microphone hears, in Hz and dB, as far as the phone knows) and then sends what it
records, mono, as binary messages, little-endian: `run` (u32), the number of the first sample (u64), when that was
recorded by the phone's own clock in ns, or -1 (i64), and the samples (f32). The last message is `{"type": "stopped",
"run": 1}`, or `{"type": "failed", "run": 1, "why": "silenced"}`, `rate` or `busy`.

A missing part ends the run with an error. Other errors come as `{"type": "error", "message": "…"}`.

| Answer | Meaning |
| --- | --- |
| `101` | Switching to the WebSocket protocol |

<!-- By hand from here -->

### `GET /calibration/status`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get calibration status.

<!-- By hand from here -->

```json
{
  "state": "done",
  "running": false,
  "progress": 1.0,
  "current_speaker": null,
  "step": null,
  "sweep": null,
  "mic": null,
  "request": { "speakers": ["FL", "FR"], "sweep_seconds": 3.0, "level_db": -12.0, "repeats": 3 },
  "speakers": ["FL", "FR"],
  "sample_rate": 48000,
  "error": null,
  "louder_db": null,
  "warnings": [],
  "drift_ppm": 0.4,
  "measurements": 2,
  "applied": false,
  "results": [
    {
      "speaker_id": "FL", "arrival_ms": 214.6, "level_db": -31.2,
      "delay_ms": 2.5, "trim_db": -3.0,
      "peq": [{ "freq_hz": 59.9, "gain_db": -7.5, "q": 4.32 }],
      "snr_db": 58.1,
      "bands": [{ "from_hz": 20.0, "to_hz": 50.0, "snr_db": 31.5 }],
      "sweeps_used": 3,
      "response": { "freqs": [20.0, 20.6], "db": [-40.1, -39.8] }
    }
  ]
}
```

`state` is `idle`, `measuring`, `analyzing`, `done`, `failed` (see `error`) or `cancelled`. While it measures:

- `step` is `noise` while it listens to the room, `sweep` while a speaker plays (`sweep` counts them from 1), and
  `check` while the first speaker plays once more.
- `mic` is what the microphone hears: `level_db` now, and `noise_db` for the room alone.

In a room that is too noisy, it stops after the first speaker that is lost in the noise. If louder sweeps could help,
`louder_db` is the level to try: send `request` again with it as `level_db`.

What the results mean:

- `delay_ms` brings the speaker in line with the farthest one. `arrival_ms` counts from no particular moment, so only
  the differences between speakers mean something.
- `trim_db` brings it down to the quietest one. It never makes a speaker louder.
- `peq` cuts peaks of the room between 20 and 500 Hz, for a subwoofer up to 150 Hz. Dips are left alone.
- `bands` says how far the speaker stood out of the noise. The bands that the corrections use need 15 dB.
- `response` is the smoothed response before correction.

### `POST /calibration/apply`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Write the corrections into the routes. Sets trim, delay and PEQ on the measured speakers' routes. With auto routing,
each layout speaker is first routed to the same channel of the output it plays on.

| Answer | Meaning |
| --- | --- |
| `200` | The new routing |
| `409` | No finished calibration, or a measured speaker has no route |

<!-- By hand from here -->

The answer is the wiring, as in [`GET /routing`](#get-routing).

### `GET /calibration/export`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The corrections as a CamillaDSP configuration. One filter per EQ band, trim and delay for the speakers that play on
one output. The capture and playback devices in it are placeholders.

| Send | Value | Meaning |
| --- | --- | --- |
| `?sink` | text | The output to export; the one most measured speakers play on by default |

| Answer | Meaning |
| --- | --- |
| `200` | The configuration |
| `404` | No speaker is routed to this output |
| `409` | No finished calibration, or a measured speaker has no route |

<!-- By hand from here -->

The answer is YAML (`application/yaml`).

### `POST /calibration/cancel`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Stop a running calibration.

| Answer | Meaning |
| --- | --- |
| `200` | Cancelling |
| `409` | No calibration is running |

<!-- By hand from here -->

## Placement

Where the speakers stand, worked out from a finished calibration. How to use it is in
[Measure where speakers stand](../room/measured-positions.md).

### `GET /placement`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Where the speakers stand, as far as it is measured. Continues the last finished calibration, which has heard every
speaker from the seat. One distance measured by tape (/placement/known) gives the distances of the other speakers.
Listening from beside the seat and from in front of it (/placement/measure) gives their directions, which are
estimates. Only speakers on one wired output can be compared; the others have a `problem` that says why. Nothing here
changes the layout but /placement/apply.

<!-- By hand from here -->

```json
{
  "run": { "state": "done", "running": false, … },
  "place": "front",
  "output": "cpal:HDMI",
  "compared": ["FL", "FR"],
  "places": ["seat", "right", "front"],
  "known": { "speaker_id": "FL", "distance_m": 1.72 },
  "speakers": [
    { "speaker_id": "FL", "distance_m": 1.72, "azimuth": -37.0, "azimuth_within": 4.0, "problem": null },
    { "speaker_id": "FR", "distance_m": 2.41, "azimuth": 26.0, "azimuth_within": 4.0, "problem": null },
    { "speaker_id": "LFE", "distance_m": null, "azimuth": null, "azimuth_within": null,
      "problem": "a subwoofer's sound is too low to time" }
  ],
  "problem": null,
  "notes": ["speakers in front and behind sound alike here, so your layout decided which it is"],
  "can_undo": false
}
```

### `POST /placement/measure`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Listen from another place. Plays the calibration's sweeps again, on the speakers that can be compared, with the
microphone where `place` says. Runs in the background: follow `run` in /placement.

| Send | Value | Meaning |
| --- | --- | --- |
| `place` (required) | `seat`, `right`, `front`, `left` or `back` | Where the microphone is, for somebody at the seat who looks to the front |
| `step_m` | number, 0.3 to 1 | How far from the seat the microphone is, in metres; 0.5 if left out |
| `level_db` | number | Sweep level in dBFS; by default the calibration's |

| Answer | Meaning |
| --- | --- |
| `202` | Listening |
| `400` | A value out of range |
| `409` | No finished calibration, fewer than two speakers to compare, playback running, or the microphone already listening |

<!-- By hand from here -->

### `POST /placement/cancel`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Stop listening.

| Answer | Meaning |
| --- | --- |
| `200` | Stopping; what was measured before stays |
| `409` | Nothing is being measured |

<!-- By hand from here -->

### `POST /placement/known`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Give one distance, measured by tape.

| Send | Value | Meaning |
| --- | --- | --- |
| `speaker_id` (required) | text |  |
| `distance_m` (required) | number, 0.2 to 30 | From the microphone at the seat to the front of the speaker, in metres |

| Answer | Meaning |
| --- | --- |
| `200` | With the distances of the other speakers |
| `400` | Out of range, or not one of the speakers that can be compared |
| `409` | No finished calibration |

<!-- By hand from here -->

### `POST /placement/apply`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Move speakers to where they were found. Changes the distance and the azimuth of these speakers in the layout in use,
and in the saved layout if it is one. Speakers that nothing was found for stay. The wiring and the corrections stay
too.

| Send | Value | Meaning |
| --- | --- | --- |
| `speakers` (required) | list of text | The speakers to move |
| `distances` | `true` or `false` | Use their distances; yes if left out |
| `directions` | `true` or `false` | Use their directions, which are estimates; yes if left out |

| Answer | Meaning |
| --- | --- |
| `200` | The new layout |
| `400` | A speaker is not in the layout |
| `409` | Nothing was found for these speakers, or a measurement is running |

<!-- By hand from here -->

### `POST /placement/undo`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Take the last /placement/apply back.

| Answer | Meaning |
| --- | --- |
| `200` | The layout as it was before |
| `409` | Nothing to undo, or the layout has changed since |

<!-- By hand from here -->

## Statistics

### `GET /stats`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get system statistics.

<!-- By hand from here -->

```json
{ "total_speakers": 2, "online_speakers": 2, "transport_state": "Playing", "has_layout": true }
```

The two counts are of [`GET /speakers`](#get-speakers): speakers on the network.

### `GET /stats/audio-levels`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get real-time audio levels measured by the engine.

<!-- By hand from here -->

```json
{
  "input_db_left": -20.0,
  "input_db_right": -20.0,
  "output_db_left": -20.0,
  "output_db_right": -20.0,
  "per_speaker_db": [-20.0, -20.0],
  "channels": [
    { "peak_db": -20.0, "rms_db": -23.0, "clipped": false },
    { "peak_db": -20.0, "rms_db": -23.0, "clipped": false }
  ],
  "input_channels": [
    { "peak_db": -20.0, "rms_db": -23.0, "clipped": false },
    { "peak_db": -20.0, "rms_db": -23.0, "clipped": false }
  ],
  "speakers": [
    { "speaker_id": "FL", "peak_db": -20.0, "rms_db": -23.0, "clipped": false },
    { "speaker_id": "FR", "peak_db": -20.0, "rms_db": -23.0, "clipped": false }
  ],
  "clipping": false,
  "source": "engine"
}
```

- `input_channels` is the file as it was decoded, and `channels` the first open output after everything is done.
- `speakers` and `per_speaker_db` go in the order of the layout. For speakers that are wired by hand they are measured
  after trim and delay. Without a layout, `per_speaker_db` has the channels of the output.
- The fields with `_db_` and `per_speaker_db` are peaks. A sine wave at −20 reads −20 as a peak and about −23 as RMS.

### `GET /stats/latency`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get the output latency budget and timeline error.

<!-- By hand from here -->

How long sound takes from the file to the speaker.

```json
{
  "output_latency_ms": 254.3,
  "timeline_error_ms": 0.02,
  "sinks": [
    {
      "id": "null:8",
      "master": true,
      "total_ms": 254.3,
      "stages": [
        { "name": "block", "ms": 21.3 },
        { "name": "queue", "ms": 233.0 },
        { "name": "device", "ms": 0.0 }
      ]
    }
  ],
  "min_ms": 0.0, "max_ms": 0.0, "mean_ms": 0.0, "stddev_ms": 0.0,
  "samples": [], "speaker_count": 0
}
```

- The stages of each open output are the block being worked on, what waits in its queue, `wait` where it waits for a
  Bluetooth output that is one speaker, and what the device needs itself.
- `output_latency_ms` is the total of the master, the output that sets the pace.
- `timeline_error_ms` is how far the master is behind (+) or ahead (−) of the moment the sound was due. It is `null`
  unless something plays.
- The fields from `min_ms` on are about the [network speakers](#get-speakers) whose output is open: `samples` has the total
  of each. Without one they are 0 and empty.

### `GET /stats/daemon`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get daemon process statistics.

<!-- By hand from here -->

```json
{ "cpu_percent": 3.1, "memory_mb": 35.3, "uptime_secs": 3600, "pid": 28725, "version": "0.1.0" }
```

`cpu_percent` is since the last time you asked, so it is 0 the first time. 100 is one processor core.

### `GET /stats/sync`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

How far the output to each network speaker is off.

<!-- By hand from here -->

```json
{
  "speakers": [
    { "id": "rtp:kitchen", "name": "Kitchen (network speaker)", "sync_error_ms": 0.02, "status": "locked" }
  ],
  "overall_status": "locked"
}
```

- `sync_error_ms` is `timeline_error_ms` in [`GET /sinks/active`](#get-sinksactive): how far the daemon is behind (+) or
  ahead (−) of schedule with this speaker's sound. It is `null` unless something plays. What the speaker itself measures
  isn't known here.
- `status` is `locked` below 5 ms, `drift` below 20 and `unlocked` from there, or `stopped`. `overall_status` is the worst
  of them, or `no_speakers`.

## Sinks & routing

*Routing* says which channel of which sink each speaker of the layout plays on.

- **Automatic**, while there are no routes: everything plays on the default sink. If it has 1 to 8 channels, they are
  taken for the usual speakers in the output's `channel_order` (`wave` for 5.1: left, right, centre, LFE, left surround,
  right surround; `alsa`: left, right, left surround, right surround, centre, LFE), and each speaker of the layout plays
  on its own. A layout with other speakers goes in order, the first speaker on
  channel 0. A 5.1 file is folded down for a stereo device.
- **By hand**: each speaker has a sink, a channel, a trim and a delay. One without a route is silent. Several sinks can
  play at once, and the first in the list is the *master*, which sets the pace.

Sinks are opened when something is loaded or a test tone starts. A device is opened with its usual number of channels,
or with more when a route needs them, or when the layout has more speakers and the output does too
(`speaker_channels`).

### `GET /sinks`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

List sinks, the default sink and the open sinks.

<!-- By hand from here -->

```json
{
  "sinks": [
    {
      "id": "cpal:hdmi:CARD=PCH,DEV=0",
      "name": "hdmi:CARD=PCH,DEV=0",
      "kind": "local_device",
      "channels": 2,
      "capabilities": {
        "discrete_channels": true,
        "stereo_zone": false,
        "max_channels": 8,
        "sample_rates": [44100, 48000, 88200, 96000, 192000]
      },
      "clock_domain": "cpal:hdmi:CARD=PCH,DEV=0",
      "is_default": false,
      "local": { "bluetooth": false, "use_as": "speakers", "expected_latency_ms": 0, "speaker_channels": 8, "channel_order": "alsa" }
    }
  ],
  "default_sink": "cpal:default",
  "active": [],
  "added_delay_ms": 0.0,
  "listeners": []
}
```

- `kind` is `local_device`, `null`, `snapcast`, `network_speaker`, `sendspin`, `aes67`, `http_stream`, `dlna` or `cast`.
- `channels` is the usual number of channels. Routes may use up to `max_channels`.
- `stereo_zone` is `true` for sinks that play a stereo mix of the whole layout. They go into [`POST /zones`](#post-zones),
  not into routes.
- `local` is on outputs of this computer only, and says how one [is used](../speakers/bluetooth.md).
- `codec` is on network speakers and Snapcast clients only: what was chosen, what is really sent, and what the speaker
  takes, as in [`POST /sinks/codec`](#post-sinkscodec).
- Snapcast clients, network speakers and Sendspin players have one channel, and are listed while they are connected.
  Their routes are kept while they are away.

The other three fields are those of `GET /sinks/active`.

### `GET /sinks/active`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The open sinks with their counters. Unlike `GET /sinks` it doesn't look for devices, so it can be read every second or
two.

<!-- By hand from here -->

```json
{
  "active": [
    {
      "id": "null:8",
      "channels": 8,
      "sample_rate": 48000,
      "queued_frames": 11183,
      "underruns": 0,
      "overruns": 0,
      "device_errors": 0,
      "master": true,
      "timeline_error_ms": 0.02,
      "slipped_frames": 0,
      "behind_ms": 0.0,
      "device_latency_ms": 0.0,
      "total_latency_ms": 254.3,
      "latency": [{ "name": "block", "ms": 21.3 }, { "name": "queue", "ms": 233.0 }, { "name": "device", "ms": 0.0 }]
    }
  ],
  "added_delay_ms": 0.0,
  "listeners": [
    {
      "id": "rtp:phone",
      "name": "Phone",
      "mode": "binaural",
      "facing": 0,
      "problem": null,
      "underruns": 0,
      "device_errors": 0
    }
  ]
}
```

- `underruns` counts how often a sink ran out of sound, and `overruns` the frames dropped because it was full.
- `timeline_error_ms` is how far it is behind (+) or ahead (−) of the schedule, and `null` unless something plays.
  `slipped_frames` counts the single frames skipped (+) or repeated (−) to keep it there: see
  [How speakers stay in time](../speakers/sync.md).
- `behind_ms` is how far a Bluetooth zone plays behind the room on purpose, and `added_delay_ms` how much later
  everything plays to wait for a Bluetooth output that is [one speaker](../speakers/bluetooth.md#as-one-speaker).
- `listeners` are network speakers that ask for what they hear, for
  [headphones or a stereo mix](../speakers/network-speakers.md#headphones-and-stereo-mixes). `mode` is `binaural`,
  `stereo_zone` or `channel:<speaker id>`, `facing` is how far the listener is turned to the right, and `problem` says
  why one doesn't hear what it asked for. While it asks for a mix, it can't be wired to a speaker of the layout.

### `POST /sinks/default`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Choose the sink auto routing plays to.

| Send | Value | Meaning |
| --- | --- | --- |
| `sink_id` (required) | text |  |

| Answer | Meaning |
| --- | --- |
| `200` | Default sink changed |
| `404` | Unknown sink |
| `409` | The sink cannot open at the current sample rate, or a calibration is running |

<!-- By hand from here -->

```json
{ "sink_id": "null:8" }
```

The answer is `{ "default_sink": "null:8" }`.

### `POST /sinks/use`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Choose how an output of this computer is used. A Bluetooth output is a stereo zone unless it is made one speaker; then
everything else plays later to stay in time with it, which `warning` says. Any other output with two channels can be
made a stereo zone. Fields that are left out stay as they are; null leaves them to the daemon. An output that becomes
one speaker leaves the zones. The choice is saved.

| Send | Value | Meaning |
| --- | --- | --- |
| `sink_id` (required) | text |  |
| `use_as` | `speakers`, `stereo_zone`, `one_speaker` or `null` |  |
| `bluetooth` | `true` or `false`, or `null` | Whether it is a Bluetooth output, where the daemon cannot tell |
| `latency_ms` | whole number, 0 to 350, or `null` | Time from sending it audio until it is heard |

| Answer | Meaning |
| --- | --- |
| `200` | The output as it is used now |
| `400` | The output cannot be used like this |
| `404` | Unknown output |
| `409` | Speakers are wired to it, or it cannot be opened again |

<!-- By hand from here -->

```json
{ "sink_id": "cpal:JBL Flip 5", "use_as": "one_speaker", "bluetooth": true, "latency_ms": 240 }
```

`stereo_zone` is for Bluetooth outputs and others with one or two channels, and `one_speaker` for Bluetooth outputs
only. The answer has the sink as in `GET /sinks`, and a `warning` that says what one speaker costs:

```json
{
  "sink": {
    "id": "cpal:JBL Flip 5",
    "local": { "bluetooth": true, "use_as": "one_speaker", "latency_ms": 240, "expected_latency_ms": 240, "speaker_channels": 1, "channel_order": "wave" }
  },
  "warning": "While JBL Flip 5 is one speaker, everything plays about 240 ms later to stay in time with it, and its sync can wander."
}
```

### `POST /sinks/codec`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Choose what a network speaker or Snapcast client is sent.

| Send | Value | Meaning |
| --- | --- | --- |
| `sink_id` (required) | text |  |
| `codec` (required) | `pcm`, `flac` or `opus` |  |

| Answer | Meaning |
| --- | --- |
| `200` | Codec chosen; an open sink changes over with the next audio |
| `400` | The sink does not take this codec, or has none to choose |
| `404` | Unknown sink, or that kind of speaker is off in this daemon |

<!-- By hand from here -->

```json
{ "sink_id": "rtp:living-left", "codec": "opus" }
```

The speaker needn't be connected, and the choice is saved. `flac` is for Snapcast only. The answer:

```json
{ "sink_id": "rtp:living-left", "codec": { "selected": "opus", "active": "opus", "available": ["pcm", "opus"] } }
```

`active` is `pcm` when the speaker can't play what was chosen.

### `GET /routing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get speaker routing.

<!-- By hand from here -->

```json
{
  "mode": "manual",
  "routes": [
    { "speaker_id": "SL", "sink_id": "null:8", "channel": 4, "trim_db": -2.0, "delay_ms": 3.5 }
  ],
  "speakers": ["FL", "FR", "C", "LFE", "SL", "SR"],
  "default_sink": "null"
}
```

### `POST /routing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Replace all routes (empty list = auto routing).

| Send | Value | Meaning |
| --- | --- | --- |
| `routes` (required) | list |  |
| `routes[].speaker_id` (required) | text |  |
| `routes[].sink_id` (required) | text |  |
| `routes[].channel` (required) | whole number, 0 or more |  |
| `routes[].trim_db` | number, −60 to 12, default 0 |  |
| `routes[].delay_ms` | number, 0 to 500, default 0 |  |
| `routes[].peq` | list, at most 10 | Parametric EQ applied before trim and delay; omitted when empty |
| `routes[].peq[].freq_hz` (required) | number, 20 to 20000 |  |
| `routes[].peq[].gain_db` (required) | number, −24 to 12 |  |
| `routes[].peq[].q` (required) | number, 0.1 to 20 |  |

| Answer | Meaning |
| --- | --- |
| `200` | Routing applied |
| `400` | Invalid route (unknown speaker or sink, channel or value out of range, speaker routed twice) |
| `409` | No layout is set, a sink cannot open, or a calibration is running |

<!-- By hand from here -->

```json
{
  "routes": [
    { "speaker_id": "FL", "sink_id": "null:8", "channel": 0 },
    { "speaker_id": "SL", "sink_id": "null:8", "channel": 4, "trim_db": -2.0, "delay_ms": 3.5 }
  ]
}
```

Channels count from 0. The answer is that of `GET /routing`. Changes hold while something plays, and it keeps its
position. A new layout drops the routes of speakers it doesn't have.

### `POST /routing/test-tone`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Play a -20 dBFS tone on one speaker, 1 kHz or 50 Hz on a subwoofer (null stops it).

| Send | Value | Meaning |
| --- | --- | --- |
| `speaker_id` | text, or `null` |  |

| Answer | Meaning |
| --- | --- |
| `200` | Tone started or stopped |
| `400` | Auto routing has no channel for this speaker |
| `404` | Speaker not in the layout |
| `409` | Playback is running |

<!-- By hand from here -->

```json
{ "speaker_id": "SL" }
```

The tone goes through the speaker's route, trim and delay included. A loaded file keeps its position.

### `GET /output/devices`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

List all output devices.

<!-- By hand from here -->

The audio devices of the daemon's computer.

```json
[
  {
    "id": "output_0", "name": "Built-in Audio", "device_type": "speaker",
    "max_channels": 2, "available": true, "is_default": true
  }
]
```

`max_channels` is the most a device takes. A Linux sound server takes 32 and folds them down: `local.speaker_channels` in
[`GET /sinks`](#get-sinks) says how many speakers there are.

### `POST /output/select`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Select output device.

| Send | Value | Meaning |
| --- | --- | --- |
| `device_id` (required) | text | An id from `GET /output/devices` |

| Answer | Meaning |
| --- | --- |
| `200` | Output device selected |
| `404` | Output device not found |
| `409` | It can't be opened, or a calibration is running; the output stays as it was |

<!-- By hand from here -->

It makes a device the default sink, by its `id` in [`GET /output/devices`](#get-outputdevices). When that isn't
possible, the answer says why and the default sink stays.
[`POST /sinks/default`](#post-sinksdefault) does the same for every kind of sink.

### `GET /output/status`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Get current output status.

<!-- By hand from here -->

What `POST /output/select` chose since the daemon started. It says nothing about what plays:
[`GET /sinks/active`](#get-sinksactive) does.

```json
{ "active": false, "device": null, "device_type": null, "channels": 0 }
```

## Live events

### `GET /events`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Live events over a WebSocket. Upgrades to a WebSocket (send the usual `Upgrade: websocket` headers). The daemon sends
JSON events (see `Event`): first `hello`, then the current state of each subscribed topic, then changes. Topics:
`transport` (same data as `/transport/playback-status`), `position` (at most 4 Hz while playing), `meters` (same data
as `/stats/audio-levels`, at `meter_hz`, opt-in), `sinks`, `speakers`, `seats` (same data as `/seats`), `calibration`
(same data as `/calibration/status`), `placement` (same data as `/placement`), `config`, `playlists` (same data as
`/playlists`), `now_playing` (same data as `/now-playing`) and `updates` (same data as `/updates`). Control messages:
`hello`, `subscribed`, `heartbeat` (every 15 s), `lagged`, `error`. At most 64 clients; client messages up to 4 KB.

Change topics by sending `{"type": "subscribe", "topics": ["transport"], "meter_hz": 10}`. OpenAPI 3.0 cannot describe
WebSocket messages; see the Live Events page in the docs for every event.

| Send | Value | Meaning |
| --- | --- | --- |
| `?topics` | text | Comma-separated topics. Default is every topic except `meters`. |
| `?meter_hz` | whole number, 1 to 20, default 10 | Meter events per second |

| Answer | Meaning |
| --- | --- |
| `101` | Switching to the WebSocket protocol |
| `400` | Unknown topic or meter_hz out of range |
| `503` | Too many event clients |

<!-- By hand from here -->

[Live events](events.md) describes every topic and message.

```json
{ "type": "transport", "seq": 42, "ts_ms": 1767225600123, "data": { "transport_state": "Playing" } }
```

## Play queue

Files and streams that play one after another. A radio station never ends, so the queue stays there until you skip it.
What `load-file`, `load-url` and `load-input` load isn't part of the queue. It is saved, and doesn't start by itself
after a restart.

### `GET /queue`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The play queue.

<!-- By hand from here -->

```json
{
  "items": [
    { "id": "5bf4571a-…", "file": "/home/you/Music/one.flac", "title": "One" },
    { "id": "9bcd12c4-…", "url": "https://radio.example/stream.mp3" },
    { "id": "c0a1f2c4-…", "library": "music/An Album/01 Song.flac", "title": "Song" }
  ],
  "current": "5bf4571a-…",
  "current_index": 0,
  "shuffle": false,
  "repeat": "off"
}
```

The items are in the order they play, also when they are shuffled.

### `POST /queue`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Add a file or URL to the queue.

| Send | Value | Meaning |
| --- | --- | --- |
| `file` | text | A path on the daemon's computer |
| `url` | text | http or https |
| `title` | text |  |
| `position` | whole number, 0 or more | 0 = first; default: the end |

| Answer | Meaning |
| --- | --- |
| `201` | Added |
| `400` | Not exactly one of file and url, or not an http/https URL |
| `409` | The queue is full (10000 items) |

<!-- By hand from here -->

```json
{ "url": "https://radio.example/stream.mp3", "title": "Morning radio", "position": 0 }
```

The answer is `{ "item": …, "queue": … }`. A missing file is found only when it is its turn.

### `DELETE /queue`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Clear the queue.

<!-- By hand from here -->

### `DELETE /queue/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Remove an item (the current one plays on, and the queue does not move on from it).

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text |  |

| Answer | Meaning |
| --- | --- |
| `200` | The queue |
| `404` | No such item |

<!-- By hand from here -->

### `POST /queue/mode`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Shuffle and repeat. What is left out stays as it is. Shuffle mixes what comes after the current item, so `items` is
always in the order it plays. Turning it off gives the queue the order it had, and it goes on from the current item.
Tracks that are added together while it is on are mixed too.

With `repeat: all` the queue starts over after its last item, in a new mix if it is shuffled. With `one` the current
item plays again and again, until `/queue/next`, `/queue/previous` or `/queue/play`.

| Send | Value | Meaning |
| --- | --- | --- |
| `shuffle` | `true` or `false` |  |
| `repeat` | `off`, `all` or `one` | What plays again by itself, the whole queue or the current item |

<!-- By hand from here -->

```json
{ "shuffle": true, "repeat": "all" }
```

The answer is the queue, as `GET /queue` gives it.

### `POST /queue/move`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Move an item to another position.

| Send | Value | Meaning |
| --- | --- | --- |
| `id` (required) | text |  |
| `to` (required) | whole number, 0 or more | Past the end means last |

| Answer | Meaning |
| --- | --- |
| `200` | The queue |
| `404` | No such item |

<!-- By hand from here -->

```json
{ "id": "9bcd12c4-…", "to": 0 }
```

### `POST /queue/play`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Load and play an item (default the current one, else the first).

| Send | Value | Meaning |
| --- | --- | --- |
| `id` | text |  |

| Answer | Meaning |
| --- | --- |
| `200` | The item is loaded and playing |
| `404` | No such item |
| `409` | No such item (an empty queue, or next at the end) |
| `502` | The item can't be loaded (a missing file, an unreachable stream) |

<!-- By hand from here -->

The answer is `{ "playing": …, "queue": … }`, also for `next` and `previous`.

### `POST /queue/next`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Load and play the item after the current one, skipping those that can't be loaded; after the last one, the first if
the queue repeats.

| Answer | Meaning |
| --- | --- |
| `200` | The item is loaded and playing |
| `409` | No such item (an empty queue, or next at the end) |
| `502` | The item can't be loaded (a missing file, an unreachable stream) |

<!-- By hand from here -->

### `POST /queue/previous`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Load and play the item before the current one (the first plays again).

| Answer | Meaning |
| --- | --- |
| `200` | The item is loaded and playing |
| `409` | No such item (an empty queue, or next at the end) |
| `502` | The item can't be loaded (a missing file, an unreachable stream) |

<!-- By hand from here -->

## Playlists

Queues [saved under a name](../listen/playlists.md). Each is a file in the folder `playlists` beside the
[setup file](../reference/configuration.md). There can be 200 of them, with up to 10,000 items each.

### `GET /playlists`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The saved playlists, by name.

<!-- By hand from here -->

```json
{
  "playlists": [
    { "id": "evening", "name": "Evening", "item_count": 12, "revision": 1 },
    { "id": "road-trip", "name": "Road trip", "item_count": 85, "revision": 4 }
  ]
}
```

`revision` goes up with every change of the playlist. It starts again when the daemon does, so only compare it with the
one from before.

### `POST /playlists`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Save the queue as a playlist. Saves the whole queue, what has played included. A shuffled queue is saved in the order
it had before.

| Send | Value | Meaning |
| --- | --- | --- |
| `name` (required) | text, at most 64 characters |  |
| `empty` | `true` or `false`, default `false` | Make one with nothing in it instead |
| `replace` | `true` or `false`, default `false` | If a playlist has this name, replace what is in it |

| Answer | Meaning |
| --- | --- |
| `200` | Replaced |
| `201` | Saved |
| `400` | Not a name of 1 to 64 characters |
| `409` | The queue is empty, the name is taken, or there are 200 playlists already |

<!-- By hand from here -->

```json
{ "name": "Road trip" }
```

### `GET /playlists/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

What is in a playlist.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |

| Answer | Meaning |
| --- | --- |
| `200` | The playlist |
| `404` | No such playlist |

<!-- By hand from here -->

The same as in the list, with its `items`. They have the same fields as those of [the queue](#get-queue).

### `PUT /playlists/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Rename a playlist (its id stays).

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |
| `name` (required) | text, at most 64 characters |  |

| Answer | Meaning |
| --- | --- |
| `200` | Renamed |
| `400` | Not a name of 1 to 64 characters |
| `404` | No such playlist |
| `409` | The name is taken |

<!-- By hand from here -->

### `DELETE /playlists/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Delete a playlist (its music stays).

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |

| Answer | Meaning |
| --- | --- |
| `204` | Deleted. No body. |
| `404` | No such playlist |

<!-- By hand from here -->

### `POST /playlists/{id}/play`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Play a playlist in place of the queue. Items that can't be loaded are skipped. If none can, the queue stays as it was.
A shuffled queue stays shuffled, and begins with any item unless `item` names one.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |
| `item` | text | The id of the item in the playlist to begin with; default: the first |

| Answer | Meaning |
| --- | --- |
| `200` | The item is loaded and playing |
| `404` | No such playlist or item |
| `409` | The playlist is empty |
| `502` | The item can't be loaded (a missing file, an unreachable stream) |

<!-- By hand from here -->

### `POST /playlists/{id}/queue`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Add a playlist to the queue.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |
| `position` | whole number, 0 or more | 0 = first; default: the end |

| Answer | Meaning |
| --- | --- |
| `201` | Added |
| `404` | No such playlist |
| `409` | The queue is full (10000 items) |

<!-- By hand from here -->

### `POST /playlists/{id}/items`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Add a track, a folder, a file or a URL to a playlist.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |
| `library` | text | The library path of a track |
| `file` | text | A path on the daemon's computer |
| `url` | text | http or https |
| `title` | text | For a file or a URL |
| `position` | whole number, 0 or more | 0 = first; default: the end |

| Answer | Meaning |
| --- | --- |
| `201` | Added |
| `400` | Not exactly one of library, file and url, or not an http/https URL |
| `404` | No such playlist, or not in the library |
| `409` | More than 1000 tracks at once, or more than 10000 in the playlist |

<!-- By hand from here -->

```json
{ "library": "music/An Album" }
```

### `DELETE /playlists/{id}/items/{item}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Take an item out of a playlist.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |
| `{item}` | text |  |

| Answer | Meaning |
| --- | --- |
| `200` | The playlist |
| `404` | No such playlist or item |

<!-- By hand from here -->

### `POST /playlists/{id}/move`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Move an item to another position.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | Made from the playlist's first name, such as `road-trip` |
| `id` (required) | text |  |
| `to` (required) | whole number, 0 or more | Past the end means last |

| Answer | Meaning |
| --- | --- |
| `200` | The playlist |
| `404` | No such playlist or item |

<!-- By hand from here -->

## Music library

Folders of the daemon's computer to look through, and files sent to it. See
[Music library and uploads](../listen/music-library.md).

### `GET /library`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The folders and tracks at a library path. A library path is `<folder id>/<sub folder>/<file>`, as answers give it;
`uploads` is the uploads folder. Paths of the daemon's file system are not accepted, and nothing outside the library's
folders is reachable, through symbolic links neither.

`album:<id>` and `artist:<id>`, from the calls below, are library paths too, here and wherever else one is asked for.
An album lists its tracks, and an artist their albums and the tracks that are in none of these.

| Send | Value | Meaning |
| --- | --- | --- |
| `?path` | text | Default: the library's folders |

| Answer | Meaning |
| --- | --- |
| `200` | What is there |
| `400` | Not a library path (`..`, a hidden name, a full path) |
| `404` | Not in the library, or not available now |

<!-- By hand from here -->

`GET /library?path=music/An%20Album`:

```json
{
  "path": "music/An Album",
  "name": "An Album",
  "parent": "music",
  "folders": [{ "name": "CD 2", "path": "music/An Album/CD 2", "available": true }],
  "tracks": [
    {
      "name": "01 Song.flac",
      "path": "music/An Album/01 Song.flac",
      "size_bytes": 31457280,
      "status": "ready",
      "title": "Song",
      "artist": "The Lowlands",
      "album": "An Album",
      "track_number": 1,
      "duration_secs": 245.2,
      "channels": 2,
      "layout": "stereo",
      "sample_rate": 44100,
      "codec": "flac"
    }
  ],
  "truncated": false,
  "index": { "scanning": false, "tracks": 1204 }
}
```

`status` is `unread` while the tags of a large folder are still being read, so ask again, and `unreadable` when a file
doesn't open as audio. `truncated` is `true` when a folder has more than 10000 entries, and the rest is left out.

### `GET /library/search`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Find artists, albums and tracks. Finds what has every word in it, whole or in part, whatever its capitals, accents and
punctuation. Tracks are searched by title, artist, album, file name and folders, albums by title and artist. The best
come first.

The daemon reads all tags in the background and keeps them, also over a restart. A search looks for new and changed
files when that was last done more than 5 minutes ago, or longer on a slow drive. While `index.scanning` is true there
can be more: ask again.

| Send | Value | Meaning |
| --- | --- | --- |
| `?q` (required) | text, at most 200 characters | What to look for, at most 200 characters |
| `?limit` | whole number, 0 to 10000, default 50 | Most entries of each kind |

| Answer | Meaning |
| --- | --- |
| `200` | What was found |
| `400` | No `q`, or a longer one |

<!-- By hand from here -->

```bash
curl 'http://127.0.0.1:8080/api/v1/library/search?q=low+water&limit=5'
```

```json
{
  "artists": [],
  "albums": [
    { "name": "Tidal Lines", "path": "album:16fab0257d417a0b", "artist": "The Lowlands",
      "track_count": 12, "duration_secs": 2710.4 }
  ],
  "tracks": [ … ],
  "totals": { "artists": 0, "albums": 1, "tracks": 3 },
  "index": { "scanning": false, "tracks": 4210 }
}
```

`tracks` has the same fields as in `GET /library`, and `totals` counts what `limit` left out too. The `path` of an
artist or album can be given wherever a library path can: to `GET /library`, `POST /library/queue` and
`POST /playlists/{id}/items`. It stays the same as long as the name does.

### `GET /library/artists`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The artists in the library, by name. An artist is who a track or a whole album is by, as the tags say. A name that is
only the album's artist with guests, like "Anna feat. Ben" on an album by Anna, is left out; a search finds it.

| Send | Value | Meaning |
| --- | --- | --- |
| `?limit` | whole number, 0 to 10000, default 10000 | Most entries |

<!-- By hand from here -->

An artist is `{ "name": "The Lowlands", "path": "artist:22421070c42ec06c", "album_count": 1, "track_count": 12 }`.

### `GET /library/albums`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The albums in the library, by title. An album is the tracks with the same album and album artist. Where files name no
album artist, it is those in one folder. The same tracks in two folders are two albums.

| Send | Value | Meaning |
| --- | --- | --- |
| `?limit` | whole number, 0 to 10000, default 10000 | Most entries |

<!-- By hand from here -->

### `POST /library/queue`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Queue a track, or every track of a folder, album or artist. A folder's own tracks come first, then those of the
folders inside it. An artist's albums come first, by title, then their other tracks.

| Send | Value | Meaning |
| --- | --- | --- |
| `path` (required) | text | Library path of any of them |
| `position` | whole number, 0 or more | 0 = first; default: the end |
| `play` | `true` or `false`, default `false` | Play the first of them now |

| Answer | Meaning |
| --- | --- |
| `201` | Queued |
| `400` | Not a library path |
| `404` | Not in the library, or a folder without tracks |
| `409` | More than 1000 tracks, or the queue is full |
| `415` | The file does not open as audio |
| `502` | Queued, but the first one could not be played |

<!-- By hand from here -->

```json
{ "path": "music/An Album", "play": true }
```

The answer is `{ "items": […], "queue": … }`.

### `POST /library/upload`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Send an audio file to the daemon. The body is the file itself, not a form. It is stored in the uploads folder once it
has arrived whole and opens as audio. Compressed bodies are refused.

| Send | Value | Meaning |
| --- | --- | --- |
| `?name` (required) | text | The file's name with its extension; one that is taken gets a number |
| the body | `application/octet-stream` |  |

| Answer | Meaning |
| --- | --- |
| `201` | Stored |
| `400` | Not a plain file name, or the upload broke off |
| `403` | Uploads are off, or the daemon has no folder for them |
| `408` | Nothing arrived for 30 seconds |
| `413` | Larger than `max_file_mb` |
| `415` | Another file type, not audio inside, a compressed body or a form |
| `429` | Four uploads are running already |
| `507` | No room: the other uploads are all in the queue, in a playlist or playing, or the disk is full |

<!-- By hand from here -->

```bash
curl -X POST --data-binary @song.flac -H 'Content-Type: application/octet-stream' \
  'http://127.0.0.1:8080/api/v1/library/upload?name=song.flac'
```

The answer is `{ "track": … }`, whose `path` can be queued. A file that is too large is refused before it is read, and
the connection closes.

### `DELETE /library/uploads/{name}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Delete an uploaded file.

| Send | Value | Meaning |
| --- | --- | --- |
| `{name}` | text |  |

| Answer | Meaning |
| --- | --- |
| `204` | Deleted. No body. |
| `400` | Not a file name |
| `404` | No such upload |
| `409` | It is playing, in the queue or in a playlist |

<!-- By hand from here -->

### `GET /library/folders`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The library's folders and the upload settings.

<!-- By hand from here -->

```json
{
  "folders": [
    { "id": "music", "name": "Music", "path": "/home/you/Music", "available": true },
    { "id": "usb", "name": "USB", "path": "/media/you/USB/music", "available": false, "error": "…" }
  ],
  "uploads": {
    "enabled": true, "available": true, "path": "/home/you/.local/share/audio-ninja/uploads",
    "max_file_mb": 500, "max_total_mb": 5000, "keep_days": 30,
    "files": 3, "used_bytes": 94371840,
    "extensions": ["aac", "flac", "iamf", "m4a", "mp3", "mp4", "oga", "ogg", "opus", "wav"]
  },
  "index": { "scanning": false, "tracks": 1204 }
}
```

### `POST /library/folders`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Add a folder of the daemon's computer. The daemon only reads it.

| Send | Value | Meaning |
| --- | --- | --- |
| `path` (required) | text | A full path on the daemon's computer; `~/` is its user's home folder |
| `name` | text, at most 64 characters | Default: the folder's own name |

| Answer | Meaning |
| --- | --- |
| `201` | Added |
| `400` | Not a full path, not a readable folder, or a whole drive |
| `409` | It overlaps a folder that is in the library |

<!-- By hand from here -->

```json
{ "path": "/home/you/Music", "name": "Music" }
```

The answer is the folder with its `id`, the first part of its library paths.

### `DELETE /library/folders/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Take a folder out of the library (its files stay).

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text |  |

| Answer | Meaning |
| --- | --- |
| `204` | Removed. No body. |
| `404` | No such folder |

<!-- By hand from here -->

### `POST /library/uploads`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Change how uploads are kept. What is left out stays as it is. Applies to the files there at once.

| Send | Value | Meaning |
| --- | --- | --- |
| `enabled` | `true` or `false` |  |
| `max_file_mb` | whole number, 1 or more |  |
| `max_total_mb` | whole number, 1 or more | At least max_file_mb |
| `keep_days` | whole number, 0 or more | 0 keeps them |

| Answer | Meaning |
| --- | --- |
| `200` | The settings now |
| `400` | Limits that make no sense |

<!-- By hand from here -->

```json
{ "max_file_mb": 200, "keep_days": 0 }
```

The answer is that of `GET /library/folders`. The folder itself can be changed only in the
[setup file](../reference/configuration.md#what-is-in-it).

### `POST /library/rescan`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Read the tags of new and changed files now.

| Answer | Meaning |
| --- | --- |
| `202` | Started. No body. |

<!-- By hand from here -->

The daemon does this by itself when it starts and when a folder is added.

## Streams & stereo zones

A *stereo zone* is a sink that plays the whole layout folded into two channels: an HTTP audio stream, a DLNA renderer,
a Google Cast device or a Bluetooth output. The front speakers go in at full level, the centre, sides and heights at
−3 dB, and the subwoofers are left out. Which side a speaker goes to comes from its label, or from its position if it
has none. See [HTTP audio streams](../speakers/http-stream.md).

### `GET /zones`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Stereo-zone sinks playing a downmix of the whole layout.

<!-- By hand from here -->

```json
{ "zones": ["http:kitchen"] }
```

### `POST /zones`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Replace the stereo-zone sinks (empty list = none). Each sink must report `capabilities.stereo_zone`. Zones play next
to the routed speakers (or the default sink in auto routing) and always carry the whole layout folded into stereo;
speakers are never routed to them one by one.

| Send | Value | Meaning |
| --- | --- | --- |
| `zones` (required) | list of text | Ids of the sinks |

| Answer | Meaning |
| --- | --- |
| `200` | Zones applied |
| `400` | Unknown sink, a sink that is not a stereo zone, or a sink listed twice |
| `409` | A sink cannot open, or a calibration is running |

<!-- By hand from here -->

```json
{ "zones": ["http:kitchen"] }
```

The answer, as that of `GET /zones`, has `warnings` when a zone may not play:

```json
{
  "zones": ["dlna:RINCON_000E58A0B1C201400_MR"],
  "warnings": ["Kitchen: the daemon listens on this computer only, so the renderer cannot fetch the stream; …"]
}
```

### `GET /streams`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

List the HTTP audio streams (http:\<name> sinks). Each stream lists its paths with the stream's share token, and full
URLs built from the request's Host header. Anyone with a URL can listen, so treat it like a password.

<!-- By hand from here -->

```json
{
  "streams": [
    {
      "name": "kitchen",
      "sink_id": "http:kitchen",
      "sample_rate": 48000,
      "buffer_ms": 1000,
      "compensated_ms": 200,
      "latency_ms": 800,
      "clients": 1,
      "connects": 3,
      "disconnects": 2,
      "in_use": true,
      "formats": ["wav", "l16", "flac"],
      "paths": { "wav": "/stream/http:kitchen.wav?t=4f1c…", "l16": "…", "flac": "…" },
      "urls": { "wav": "http://192.168.1.20:8080/stream/http:kitchen.wav?t=4f1c…", "l16": "…", "flac": "…" }
    }
  ]
}
```

`buffer_ms` is how much the players are expected to hold back. Sound is sent up to 200 ms early to make up for it
(`compensated_ms`). The rest, `latency_ms`, is how much later than the other outputs the stream is heard.

### `POST /streams`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Make an HTTP audio stream (saved in the setup).

| Send | Value | Meaning |
| --- | --- | --- |
| `name` (required) | text | 1-32 of a-z, 0-9, '-' and '_'; the sink id is http:\<name> |
| `buffer_ms` | whole number, default 1000 | How much the players are expected to buffer (0-30000) |

| Answer | Meaning |
| --- | --- |
| `201` | Stream made |
| `400` | Invalid name or buffer_ms |
| `409` | A stream with that name exists |

<!-- By hand from here -->

```json
{ "name": "kitchen", "buffer_ms": 1000 }
```

The answer is the stream as in `GET /streams`.

### `DELETE /streams/{name}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Remove an HTTP audio stream (and take it out of the zones).

| Send | Value | Meaning |
| --- | --- | --- |
| `{name}` | text |  |

| Answer | Meaning |
| --- | --- |
| `204` | Removed; its listeners' connections end. No body. |
| `404` | No such stream |

<!-- By hand from here -->

### `GET /stream/{file}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The audio stream itself. `{file}` is `<sink-id>.<ext>`: `wav` (16-bit PCM, sizes unknown), `l16` (`audio/L16`,
big-endian, no header) or `flac`. The stream token `t` is the only access check (no bearer token), so renderers the
daemon instructs can fetch it. While nothing plays, the stream carries silence. HEAD returns the headers only. A
sample-rate change ends the connection; reconnect to get the new rate.

| Send | Value | Meaning |
| --- | --- | --- |
| `{file}` | text |  |
| `?t` (required) | text |  |

| Answer | Meaning |
| --- | --- |
| `200` | An endless audio stream |
| `403` | Missing, wrong or expired stream token |
| `404` | No such stream, or an unknown format |

<!-- By hand from here -->

This address goes after `http://127.0.0.1:8080`, without `/api/v1`. Take it, with its token, from
[`GET /streams`](#get-streams).

| Format | `Content-Type` | What is in it |
|---|---|---|
| `wav` | `audio/wav` | 16-bit PCM. The sizes in the header say "unknown" |
| `l16` | `audio/L16;rate=48000;channels=2` | Raw 16-bit PCM, big-endian, without a header |
| `flac` | `audio/flac` | 16-bit FLAC |

There is no MP3.

## DLNA renderers

DLNA and UPnP renderers, Sonos included. Each is the stereo zone `dlna:<udn>`: put it into the [zones](#post-zones) to
play on it. See [DLNA and Sonos](../speakers/dlna.md). Tested in simulation only.

### `GET /dlna`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The DLNA/UPnP renderers (Sonos included) found or saved. Each renderer is the stereo-zone sink dlna:\<udn>; put it in
the zones to play the layout on it. Renderers on other devices can only fetch their streams when the daemon listens
beyond loopback (--bind 0.0.0.0).

<!-- By hand from here -->

```json
{
  "enabled": true,
  "discovering": true,
  "network_reachable": true,
  "renderers": [
    {
      "id": "dlna:RINCON_000E58A0B1C201400_MR",
      "udn": "RINCON_000E58A0B1C201400_MR",
      "name": "Kitchen",
      "manufacturer": "Sonos, Inc.",
      "model": "Sonos One",
      "address": "192.168.1.30",
      "online": true,
      "buffer_ms": 2000,
      "latency_ms": 1800,
      "format": null,
      "supported_formats": ["flac", "wav", "l16"],
      "playing_format": "flac",
      "state": "playing",
      "last_error": null,
      "in_use": true,
      "clients": 1,
      "has_volume": true
    }
  ]
}
```

`state` is `idle`, `starting`, `playing` or `error`, with the reason in `last_error`. There is a `warning` while the
daemon listens on its own computer only, because renderers can't fetch their stream then.

### `POST /dlna/search`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Search for renderers now (SSDP; takes about 3 s).

| Answer | Meaning |
| --- | --- |
| `200` | Renderers after the search |
| `409` | DLNA is off in this daemon |

<!-- By hand from here -->

The answer is that of `GET /dlna`.

### `GET /dlna/{udn}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

One renderer.

| Send | Value | Meaning |
| --- | --- | --- |
| `{udn}` | text |  |

| Answer | Meaning |
| --- | --- |
| `200` | The renderer |
| `404` | No such renderer |

<!-- By hand from here -->

### `POST /dlna/{udn}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Set a renderer's buffering (its delay) or stream format (saved).

| Send | Value | Meaning |
| --- | --- | --- |
| `{udn}` | text |  |
| `buffer_ms` | whole number | 0-30000 |
| `format` | `flac`, `wav`, `l16` or `auto` |  |

| Answer | Meaning |
| --- | --- |
| `200` | The renderer |
| `400` | Bad buffer_ms or format |
| `404` | No such renderer |

<!-- By hand from here -->

```json
{ "buffer_ms": 2500, "format": "wav" }
```

A renderer that is playing starts again with the new setting.

### `GET /dlna/{udn}/volume`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The renderer's volume (RenderingControl).

| Send | Value | Meaning |
| --- | --- | --- |
| `{udn}` | text |  |

| Answer | Meaning |
| --- | --- |
| `200` | Volume |
| `404` | No such renderer |
| `502` | The renderer did not answer, or has no volume control |

<!-- By hand from here -->

```json
{ "volume": 40 }
```

### `POST /dlna/{udn}/volume`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Set the renderer's volume.

| Send | Value | Meaning |
| --- | --- | --- |
| `{udn}` | text |  |
| `volume` (required) | whole number, 0 to 100 |  |

| Answer | Meaning |
| --- | --- |
| `200` | Volume set |
| `400` | Volume above 100 |
| `404` | No such renderer |
| `502` | The renderer did not answer, or has no volume control |

<!-- By hand from here -->

## Google Cast devices

Google Cast speakers, displays and speaker groups. Each is the stereo zone `cast:<device_id>`: put it into the
[zones](#post-zones) to play on it. See [Google Cast](../speakers/google-cast.md). Tested in simulation only.

### `GET /cast`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The Google Cast devices and speaker groups found or saved. Each device is the stereo-zone sink cast:\<id>; put it in
the zones to play the layout on it. Devices can only fetch their streams when the daemon listens beyond loopback
(--bind 0.0.0.0).

<!-- By hand from here -->

```json
{
  "enabled": true,
  "discovering": true,
  "network_reachable": true,
  "devices": [
    {
      "id": "cast:5f9ec1b3ed5979bb4530745bdbe1f4a0",
      "device_id": "5f9ec1b3ed5979bb4530745bdbe1f4a0",
      "name": "Den",
      "model": "Nest Mini",
      "group": false,
      "address": "192.168.1.31:8009",
      "online": true,
      "buffer_ms": 3000,
      "latency_ms": 2800,
      "format": null,
      "playing_format": "wav",
      "state": "playing",
      "last_error": null,
      "in_use": true,
      "clients": 1
    }
  ]
}
```

`state` is `idle`, `starting`, `playing`, `paused` (from another app), `taken_over` (something else plays on it, or
another app stopped it) or `error`. The last two come with a `last_error`. `warning` is as for DLNA.

### `POST /cast/search`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Listen for devices now (mDNS; takes about 3 s).

| Answer | Meaning |
| --- | --- |
| `200` | Devices after the search |
| `409` | Google Cast is off in this daemon |

<!-- By hand from here -->

The answer is that of `GET /cast`.

### `GET /cast/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

One device.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The `device_id` |

| Answer | Meaning |
| --- | --- |
| `200` | The device |
| `404` | No such device |

<!-- By hand from here -->

### `POST /cast/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Set a device's buffering (its delay) or stream format (saved).

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The `device_id` |
| `buffer_ms` | whole number | 0-30000 |
| `format` | `wav`, `flac` or `auto` |  |

| Answer | Meaning |
| --- | --- |
| `200` | The device |
| `400` | Bad buffer_ms or format |
| `404` | No such device |

<!-- By hand from here -->

```json
{ "buffer_ms": 4500, "format": "flac" }
```

### `POST /cast/{id}/start`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Play on a device again, in place of whatever runs on it now. Someone may cast something else to a device in the zones,
or stop it from their phone. The daemon then leaves it alone (state taken_over) until this call, or until the device
is put in the zones again.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The `device_id` |

| Answer | Meaning |
| --- | --- |
| `200` | The device |
| `404` | No such device |
| `409` | The device is not in a stereo zone, or nothing has played yet |

<!-- By hand from here -->

### `GET /cast/{id}/volume`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The device's own volume.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The `device_id` |

| Answer | Meaning |
| --- | --- |
| `200` | Volume |
| `404` | No such device |
| `502` | The device did not answer |

<!-- By hand from here -->

```json
{ "volume": 40 }
```

### `POST /cast/{id}/volume`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Set the device's own volume.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The `device_id` |
| `volume` (required) | whole number, 0 to 100 |  |

| Answer | Meaning |
| --- | --- |
| `200` | Volume set |
| `400` | Volume above 100 |
| `404` | No such device |
| `502` | The device did not answer, or its volume is fixed |

<!-- By hand from here -->

## Auracast broadcast

Experimental, and only in a daemon built with the `auracast` feature on Linux. While it is on, the stereo zone
`bluetooth:auracast` is there: put it into the [zones](#post-zones) to play on it. See
[Broadcast with Auracast](../speakers/auracast.md). Tested in simulation only.

### `GET /auracast`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The Auracast broadcast, and how it goes. Experimental. Only Linux, and only builds with the `auracast` feature, can
broadcast: `available` says whether this one can.

<!-- By hand from here -->

```json
{
  "available": true,
  "unavailable": null,
  "enabled": true,
  "name": "Garden party",
  "quality": "high",
  "code_set": true,
  "state": "on_air",
  "problem": null,
  "sink_id": "bluetooth:auracast"
}
```

### `POST /auracast`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Turn the Auracast broadcast on or off, or change it (saved). What is left out stays as it is. The computer's sound
system starts again each time, so its own sound stops for a moment, and Bluetooth may be switched off and on. While
the broadcast is on, its output is `bluetooth:auracast`, a stereo zone.

| Send | Value | Meaning |
| --- | --- | --- |
| `enabled` | `true` or `false` |  |
| `name` | text, at most 32 characters | What speakers, earbuds and phones list it as |
| `code` | text, at most 16 characters | What listeners have to enter, 4 to 16 ASCII characters. Never shown again. Empty for none: then anyone near can listen |
| `quality` | `standard` or `high` | standard: 24 kHz, which every receiver can play. high: 48 kHz, which hearing aids often can't |

| Answer | Meaning |
| --- | --- |
| `200` | The broadcast, usually still `starting` |
| `400` | A name or code that cannot be used |
| `409` | This build or system can't broadcast |
| `500` | The code could not be saved |

<!-- By hand from here -->

```bash
curl -X POST http://localhost:8080/api/v1/auracast -H 'Content-Type: application/json' \
  -d '{"enabled": true, "name": "Garden party", "code": "Quiet please"}'
```

## Receivers

What phones, apps and music servers can play to. See [Play from your phone](../listen/receivers.md) and
[Music Assistant and Snapcast](../listen/music-servers.md). Tested in simulation only.

### `GET /receivers`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

What phones and apps can play to, who is sending, and the policy. Receivers are off until turned on. Each listens on a
port of its own for devices on the local network, without the API token; the API is not on that port. `snapcast` does
not listen: it connects to a Snapcast server.

<!-- By hand from here -->

```json
{
  "policy": "last_wins",
  "active": {
    "receiver": "dlna",
    "sender": { "address": "192.168.1.9", "name": "Android/16 UPnP/1.0" },
    "track": { "title": "Song", "artist": "The Band", "album": "LP", "duration_ms": 205000 }
  },
  "receivers": [
    {
      "id": "dlna",
      "label": "DLNA / UPnP",
      "enabled": true,
      "state": "active",
      "name": "Living room",
      "port": 49210,
      "address": "0.0.0.0:49210"
    },
    { "id": "airplay", "label": "AirPlay 1", "enabled": false, "state": "off", "name": "Audio Ninja", "port": 49220 }
  ]
}
```

- `active` is who sends what plays or is paused, or `null`. What the app doesn't say is missing.
- `state` is `off`, `waiting` (on, and nobody sends), `active`, or `error` (on, but it couldn't start: see
  `last_error`).
- `warning` says why apps may not find it, why the last sender couldn't play, or why `snapcast` isn't connected.
- `snapcast` has `server`, if one is set, and `connected_to`. Its `port` is the server's.

### `POST /receivers`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Set what happens when a sender starts while something plays (saved).

| Send | Value | Meaning |
| --- | --- | --- |
| `policy` (required) | `last_wins` or `keep_playing` | last_wins: a new sender takes over whatever plays. keep_playing: it is refused until that is paused, stopped or over. |

<!-- By hand from here -->

```json
{ "policy": "keep_playing" }
```

### `GET /receivers/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

One receiver.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | `dlna`, `airplay`, `snapcast` or `sendspin` |

| Answer | Meaning |
| --- | --- |
| `200` | The receiver |
| `404` | No such receiver |

<!-- By hand from here -->

### `POST /receivers/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Turn a receiver on or off, or change its name, port or server (saved). A new name, port or server restarts it, which
stops what it plays.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | `dlna`, `airplay`, `snapcast` or `sendspin` |
| `enabled` | `true` or `false` |  |
| `name` | text, at most 64 characters | What senders call it |
| `port` | whole number, 1 to 65535 | The port it listens on; for `snapcast` the server's |
| `server` | text | Only for `snapcast`: the server to play from, `host` or `host:port`. Empty looks for one on the network. |

| Answer | Meaning |
| --- | --- |
| `200` | The receiver |
| `400` | Bad name, port or server |
| `404` | No such receiver |
| `409` | It cannot listen on the port; everything stays as it was |

<!-- By hand from here -->

```json
{ "enabled": true, "name": "Living room", "port": 49210 }
```

### `POST /receivers/{id}/pairing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Pair a server with a receiver, and choose whether others may play. `open` accepts pairing for five minutes: pair in
the server then, and type the `code` from the receiver's `pairing` into it. What servers that are not paired send is
silent meanwhile. `unpaired_access` is saved.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | `sendspin`: the other receivers have no pairing |
| `open` | `true` or `false` | true: accept pairing; false: stop |
| `unpaired_access` | `true` or `false` | Whether servers that are not paired may play |

| Answer | Meaning |
| --- | --- |
| `200` | The receiver |
| `404` | No such receiver, or it has no pairing |
| `409` | The receiver is off |

<!-- By hand from here -->

```json
{ "open": true }
```

The answer is the receiver. Its `pairing` says how it goes:

```json
{
  "unpaired_access": false,
  "open": true,
  "code": "123456",
  "wrong_codes": 0,
  "servers": [{ "id": "…", "name": "Music Assistant", "connected": true }]
}
```

`code` is there once a server asks for it. After a wrong one it changes, and `wrong_codes` goes up. `waiting` names a
server that asked while pairing wasn't open, and `just_paired` the last one that was paired.

### `GET /receivers/{id}/pairing/token`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The receiver's pairing token. A server that is given it pairs without a code, at any time. Keep it as secret as a
password.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | `sendspin` |

| Answer | Meaning |
| --- | --- |
| `200` | The token |
| `404` | No such receiver, or it has no pairing |
| `409` | The receiver is off |

<!-- By hand from here -->

```json
{ "token": "SP:0…" }
```

### `DELETE /receivers/{id}/pairing/{server}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Forget a paired server. It is disconnected, and is then a server like any other.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | `sendspin` |
| `{server}` | text | The `id` of a paired server |

| Answer | Meaning |
| --- | --- |
| `200` | The receiver |
| `404` | No such receiver or server, or the receiver has no pairing |
| `409` | The receiver is off |

<!-- By hand from here -->

## Updates

See [Update Audio Ninja](../get-started/update.md).

### `GET /updates`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Whether a newer version is out, and how to update the daemon's computer. What the last check found; this asks nobody.
The daemon asks GitHub a minute after it starts and then once a day, unless that is off.

<!-- By hand from here -->

```json
{
  "current": "0.2.0",
  "available": true,
  "latest": {
    "version": "0.3.0",
    "page": "https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v0.3.0",
    "published_at": "2027-01-05T10:00:00Z",
    "test_version": false
  },
  "guidance": "Download audio-ninja_0.3.0-1_amd64.deb from the release page on the daemon's computer, …",
  "command": "sudo apt install ./audio-ninja_0.3.0-1_amd64.deb",
  "automatic": true,
  "automatic_allowed": true,
  "checked_at_ms": 1799143200000,
  "error": null
}
```

- `latest` is the newest release for this daemon: one with a test version is told of test versions too. It is `null` until
  GitHub has answered, and while there is no release.
- `guidance` and `command` are `null` while `available` is `false`. `command` is there only for a `.deb`, `.rpm` or Arch
  package.
- `checked_at_ms` is when GitHub last answered, in milliseconds since 1970. `error` says why the last check didn't work.

### `POST /updates`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Turn the daily check on or off (saved).

| Send | Value | Meaning |
| --- | --- | --- |
| `automatic` (required) | `true` or `false` | Ask GitHub once a day |

| Answer | Meaning |
| --- | --- |
| `200` | What is known |
| `409` | The daemon was started with `--no-update-check` |

<!-- By hand from here -->

### `POST /updates/check`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Ask GitHub now whether a newer version is out. An answer from the last minute is used again. If GitHub can't be asked,
`error` says why, and what was known stays.

<!-- By hand from here -->

## Home Assistant (MQTT)

See [Home Assistant](../home-assistant.md).

### `GET /mqtt`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The MQTT broker for Home Assistant, and whether the daemon is connected.

<!-- By hand from here -->

```json
{
  "state": "connected",
  "broker": "homeassistant.local",
  "username": "audio-ninja",
  "password_set": true,
  "base_topic": "audio-ninja",
  "discovery_prefix": "homeassistant",
  "last_error": null
}
```

### `POST /mqtt`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Set the broker and the login, or turn it off (saved). What is left out stays as it is; an empty text sets a value back
to its default, and an empty `broker` turns it off. The stored password is forgotten when the broker or the user name
changes, unless a new one is given.

| Send | Value | Meaning |
| --- | --- | --- |
| `broker` | text | `host` or `host:port` (default port 1883) |
| `username` | text |  |
| `password` | text | Never shown again |
| `base_topic` | text | What every topic starts with |
| `discovery_prefix` | text | Home Assistant's discovery prefix |

| Answer | Meaning |
| --- | --- |
| `200` | The connection, usually still `connecting` |
| `400` | An address, topic or login that cannot be used |
| `500` | The password could not be saved |

<!-- By hand from here -->

```json
{ "broker": "homeassistant.local", "username": "audio-ninja", "password": "…" }
```

The answer is that of `GET /mqtt`.

## Sendspin players

The players of the daemon's own [Sendspin server](../speakers/sendspin.md), which `--sendspin-port` turns on.

### `GET /sendspin/players`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The players of the daemon's Sendspin server, and how pairing them goes. Each is also the output `sendspin:<id>`.

<!-- By hand from here -->

```json
{
  "enabled": true,
  "players": [
    {
      "id": "…",
      "name": "Kitchen",
      "connected": true,
      "paired": false,
      "forgot": false,
      "unpaired_access": false,
      "takes_code": true,
      "takes_token": false,
      "pairing": { "state": "enter_code", "digits": 6, "dynamic": true, "wrong_codes": 0 }
    }
  ]
}
```

`pairing` is there while a player is being paired. Its `state` is `waiting`, `enter_code`, `checking` or `failed`, with
a `reason`. A `dynamic` code is shown or spoken by the player now, and any other is printed on it.

### `POST /sendspin/players/{id}/pairing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Pair a player. With an empty body the player is asked for a code; once its `pairing` is `enter_code`, send the `code`.
With its `token` no code is needed.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The player's id |
| `token` | text | The player's pairing token |
| `code` | text | The digits it shows or that are printed on it |

| Answer | Meaning |
| --- | --- |
| `200` | The player |
| `404` | No such player |
| `409` | It cannot be paired this way or not now, or the Sendspin server is off |

<!-- By hand from here -->

`{}` asks the player for a code. Then send it:

```json
{ "code": "123-456" }
```

### `DELETE /sendspin/players/{id}/pairing`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Stop pairing a player.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The player's id |

| Answer | Meaning |
| --- | --- |
| `204` | Stopped, or it was not being paired. No body. |
| `409` | The Sendspin server is off |

<!-- By hand from here -->

### `DELETE /sendspin/players/{id}`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

Give up the pairing with a player. The player is told, if it is connected.

| Send | Value | Meaning |
| --- | --- | --- |
| `{id}` | text | The player's id |

| Answer | Meaning |
| --- | --- |
| `204` | It is not paired any more. No body. |
| `404` | It was not paired |
| `409` | The Sendspin server is off |

<!-- By hand from here -->

## AES67 stream

### `GET /aes67`

<!-- From openapi.yaml, by scripts/api-reference.mjs -->

The AES67 stream and its PTP clock. `enabled` is false (and nothing else is returned) when the daemon was started
without `--aes67-dest`.

<!-- By hand from here -->

```json
{
  "enabled": true,
  "name": "Audio Ninja",
  "destination": "239.69.1.10:5004",
  "source": "192.168.1.20",
  "channels": 8,
  "latency_ms": 10.0,
  "in_use": true,
  "ptp": {
    "role": "following",
    "domain": 0,
    "identity": "02-5C-1A-FF-FE-3B-77-10",
    "grandmaster": "00-1D-C1-FF-FE-12-34-56",
    "master_address": "192.168.1.2",
    "synced": true,
    "offset_ms": 1734911234567.89,
    "path_delay_us": 85.0
  },
  "sdp": "v=0\r\no=- 3975785412 1 IN IP4 192.168.1.20\r\n…"
}
```

`role` is `listening` (no time yet), `leading` (this daemon gives the time) or `following`. While it isn't `synced`, the
stream sends nothing. See [AES67](../speakers/aes67.md).

## Known limits

- **Sample rates**: a file plays at its own rate if every sink in use can. If not, it is converted to the first of 48,
  44.1 and 96 kHz that all of them take. `sample_rate` in [`GET /sinks/active`](#get-sinksactive) shows which.
- **Device names**: a device is known by its name, and on Linux that can change when hardware does.
- **Channels without a meaning**: a file with 9 channels, for example, says nothing about where they belong. Channel 1
  plays on the first speaker of the layout, and so on.
