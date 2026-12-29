---
title: Audio Ninja Daemon API Documentation
---

## OpenAPI Specification

See [openapi.yaml](../../../../../crates/daemon/openapi.yaml) for the complete OpenAPI 3.0 specification.

## Base URL

```text
http://127.0.0.1:8080/api/v1
```

## Authentication

The daemon listens on `127.0.0.1` unless remote access is on (`--bind`, or `bind` under
`[api]` in the setup file; see [Remote access](../reference/configuration.md#remote-access-and-the-api-token)).

- Requests from **other devices** must send the API token:
  `Authorization: Bearer <token>`. Show it on the daemon computer with
  `audio-ninja token show`.
- Requests from the **daemon's own computer** need no token, unless the daemon runs with
  `--require-token-for-loopback` (or `require_token_for_loopback = true` under `[api]`).
- A request without the token where one is needed, or with a wrong one, gets
  `401 Unauthorized` with `WWW-Authenticate: Bearer` and an `error` message.

```bash
curl -H "Authorization: Bearer $AUDIO_NINJA_TOKEN" http://192.168.1.20:8080/api/v1/status
```

Browsers can't set `Authorization` on a WebSocket, so the live events stream
(`/api/v1/events`, and no other route) also takes the token as `?access_token=<token>` or
as a `bearer.<token>` entry in `Sec-WebSocket-Protocol`. HTTP audio streams under
`/stream/` don't use the API token: each stream URL carries its own stream token, because
speakers that pull them can't send headers.

### `POST /auth/token/rotate`

Make a new token. The old one stops working at once, and the new one is saved to the
`api-token` file next to the setup file.

**Response:**

```json
{
  "token": "3f9c2a7e5b1d4c8fa06e92d17b3c5a4e8d2f1b6c9a0e7d3f5b8c1a4e6d9f2b7c",
  "saved": true
}
```

`saved` is `false` when the daemon runs with `--no-config`: the token then lasts until
the daemon stops.

## Endpoints

### Status & Info

#### `GET /status`

Get daemon runtime status.

**Response:**

```json
{
  "status": "running",
  "version": "0.1.0",
  "uptime_secs": 3600
}
```

#### `GET /info`

Get daemon capabilities and features.

**Response:**

```json
{
  "name": "Audio Ninja Engine",
  "version": "0.1.0",
  "features": ["IAMF", "VBAP", "HOA", "RTP Transport", "Room Calibration"]
}
```

#### `GET /config`

The setup the daemon keeps on disk, where it is kept, and any problems with it. See the
[configuration guide](../reference/configuration.md#the-setup-file).

**Response:**

```json
{
  "path": "/home/me/.config/audio-ninja/daemon.toml",
  "persistent": true,
  "config": {
    "version": 1,
    "default_sink": "null:8",
    "processing": { "loudness": null, "drc": "music", "headroom_db": 3.0, "binaural": false },
    "layout": { "name": "5.1", "speakers": [ ... ] },
    "routes": [ { "speaker_id": "FL", "sink_id": "null:8", "channel": 0, "trim_db": 0.0, "delay_ms": 0.0 } ]
  },
  "warnings": []
}
```

- `config` is the setup as you chose it. It can differ from what is playing: a route
  to an unplugged device stays here (with a warning) while the engine falls back to auto.
- `persistent` is `false` when changes are not saved: the file is newer than this
  daemon, or could not be read. With `--no-config`, `path` and `config` are `null`.
- Layout, routing, default sink (including `POST /output/select`) and processing
  changes are saved as they are made.

### Speaker Management

#### `GET /speakers`

List all discovered speakers.

**Response:**

```json
[
  {
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "name": "Left Speaker",
    "address": "192.168.1.100",
    "position": {
      "azimuth": -30.0,
      "elevation": 0.0,
      "distance": 2.0
    },
    "online": true
  }
]
```

#### `POST /speakers/discover`

Deprecated: does nothing. Network speakers join by themselves once they are running and
appear in `GET /sinks`. The route stays so that existing clients don't get an error.

**Response:** `202 Accepted`

#### `GET /speakers/{id}`

Get information about a specific speaker.

**Parameters:**

- `id` (UUID): Speaker ID

**Response:**

```json
{
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "name": "Left Speaker",
  "address": "192.168.1.100",
  "position": {
    "azimuth": -30.0,
    "elevation": 0.0,
    "distance": 2.0
  },
  "online": true
}
```

**Error:** `404 Not Found` if speaker doesn't exist

#### `DELETE /speakers/{id}`

Remove a speaker from the system.

**Parameters:**

- `id` (UUID): Speaker ID

**Response:** `204 No Content`

**Error:** `404 Not Found` if speaker doesn't exist

#### `GET /speakers/{id}/stats`

Get statistics for a specific speaker.

**Parameters:**

- `id` (UUID): Speaker ID

**Response:**

```json
{
  "packets_sent": 10000,
  "packets_lost": 5,
  "latency_ms": 12.5,
  "jitter_ms": 2.1,
  "buffer_fill": 0.75
}
```

**Error:** `404 Not Found` if speaker doesn't exist

### Layout Configuration

A layout is a list of speakers. Each speaker has:

| Field | Meaning |
|---|---|
| `id` | Stable key, chosen by you: 1–64 letters, digits, `-`, `_` or `.`, starting with a letter or digit. Routes, calibration and meters refer to it, so it stays the same when you rename or move the speaker. |
| `name` | Display name (defaults to the id). |
| `label` | Optional ITU-R BS.2051 position label: `M+030` (ear height, 30° left), `U-045` (upper layer, 45° right), `T+000` (overhead), `B+000` (below), `LFE1`–`LFE4`. Each label once per layout. |
| `kind` | `full_range` or `subwoofer`. A speaker labelled `LFE…` is a subwoofer. |
| `azimuth` | Degrees from straight ahead, **positive to the right**, −180 to 180. Note that BS.2051 labels count the other way: `M+030` is at azimuth −30. |
| `elevation` | Degrees, positive up, −90 to 90. |
| `distance` | Metres from the listening position, above 0 and at most 100. |
| `max_spl_db`, `latency` | Maximum level and fixed latency (seconds). |

A layout holds 1 to 64 speakers. `based_on` names the preset it started from, if any.

#### `GET /layout`

Get the current speaker layout.

**Response:**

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
      "position": { "x": -0.5, "y": 0.866, "z": 0.0 }
    }
  ]
}
```

`role` and the Cartesian `position` (x right, y front, z up, in metres) are derived from
the fields above and kept for clients written before layout model v2. Custom speakers
without a standard label report `{"Custom": "<id>"}` as their role.

**Error:** `404 Not Found` if no layout is configured

#### `POST /layout`

Set the speaker layout from a preset or from your own speakers. The answer is the new
layout, as `GET /layout` returns it. It is not a [saved layout](#saved-layouts), so none
is active afterwards.

**From a preset:**

```json
{ "preset": "5.1" }
```

`preset` is an id or alias from [`GET /layouts/presets`](#get-layoutspresets), like
`stereo`, `7.1.4` or `22.2`. Speaker ids (`FL`, `C`, `LFE`, `TFL`…) mean the same place in
every preset, so routes survive a change of preset. An optional `name` renames the layout.

**Your own speakers** (optionally `based_on` a preset, to record where you started):

```json
{
  "name": "Living room",
  "based_on": "5.1",
  "speakers": [
    { "id": "left", "name": "Bookshelf left", "label": "M+030", "azimuth": -28.0, "elevation": 0.0, "distance": 2.6 },
    { "id": "right", "name": "Bookshelf right", "label": "M-030", "azimuth": 31.0, "distance": 2.5 },
    { "id": "sub", "label": "LFE1", "distance": 2.8 },
    { "id": "kitchen", "name": "Kitchen", "azimuth": 135.0, "distance": 5.5 }
  ]
}
```

A speaker needs an `azimuth` or a `label`; with only a label it is placed at the label's
nominal position (ear height 0°, upper layer 30°, overhead 90°, below −30°). `elevation`
defaults to 0, `distance` to 1 m, `max_spl_db` to 110 and `latency` to 0. Azimuths outside −180..180 are
wrapped (330 becomes
−30).

Routes are keyed by speaker id: renaming, moving or relabelling a speaker keeps its
routes. Routes for ids that are no longer in the layout are dropped.

The v0.1 request shape is still accepted: `speaker_id` instead of `id`, which then also
becomes the name.

**Response:** `200 OK` with the layout

**Error:** `400 Bad Request` with an `error` message for an unknown preset, more than 64
speakers, a repeated id or label, an invalid id or label, an `LFE` label on a full-range
speaker, a speaker with neither azimuth nor label, or a position out of range. The
current layout is left as it was.

#### `GET /layouts/presets`

The ready-made layouts, in the order to show them, and the groups to show them in. A preset
can be in several groups. The list stays the same while the daemon runs. What each one is
for: [Preset speaker layouts](../room/preset-layouts.mdx).

**Response:**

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
          "position": { "x": -0.5, "y": 0.866, "z": 0.0 }
        }
      ]
    }
  ]
}
```

An `id` never changes. `aliases` are other names the `preset` of a request takes, `source`
says where the angles come from, and `speakers` are what `POST /layout` would set.

### Saved Layouts

Named layouts to switch between. The *active* one is the saved layout in use, the one
`GET /layout` shows. How wiring follows a switch, and the file format:
[Saved speaker layouts](../room/saved-layouts.md).

#### `GET /layouts`

```json
{
  "active": "living-room",
  "layouts": [
    { "id": "living-room", "name": "Living room", "based_on": "5.1", "speaker_count": 6, "active": true },
    { "id": "desk", "name": "Desk", "speaker_count": 2, "active": false }
  ]
}
```

`active` is `null` when the layout in use is not a saved one.

#### `POST /layouts`

Save a layout without playing on it. The body is that of [`POST /layout`](#post-layout):
`{ "preset": "5.1", "name": "Living room" }` saves a copy of a preset to change later. With
only a `name` (or an empty object) it saves the layout in use, which becomes the active
one.

**Response:** `201 Created` with the saved layout: the fields of `GET /layout` plus `id`
(made from the name, unique, never changed) and `active`

**Error:** `400` for an invalid layout, `409` if there is no layout in use to save or 100
are saved already

#### `GET /layouts/:id`

One saved layout. `404` if there is none with this id; the same holds for the calls below.

#### `PUT /layouts/:id`

Change a saved layout: `speakers` (or a `preset`) replaces its speakers, a `name` alone
renames it. The body may be what `GET /layouts/:id` returned, edited. A change to the active
layout applies at once and answers like `activate`.

#### `DELETE /layouts/:id`

`204 No Content`. Deleting the active layout changes nothing that plays.

#### `POST /layouts/:id/activate`

Play on a saved layout. While audio plays, the sound fades out and in again instead of
clicking.

**Response:** the saved layout, with

```json
{ "active": true, "routing_mode": "manual", "needs_wiring": ["SR"] }
```

`needs_wiring` lists the speakers that play nothing until you [route](#post-routing) them,
including those whose output is missing right now. It is empty when auto routing plays the
layout, unless the speakers were wired by hand before the switch.

**Error:** `409` while a calibration runs or if an output cannot open; the old layout plays
on

#### `GET /layouts/:id/export`

The layout as a [versioned JSON file](../room/saved-layouts.md#the-file), named
`<id>.layout.json`.

#### `POST /layouts/import`

Save the layout in an exported file, sent as the body. It is always a new saved layout, with
a new id if the name's is taken.

**Response:** `201 Created` with the saved layout

**Error:** `400` with a message for another kind of file, a file from a newer version, or an
invalid layout; `409` if 100 are saved already

### Transport Control

Positions and lengths are in **frames** (one sample per channel).

#### `POST /transport/load-file`

Open an audio file for playback. WAV (PCM or float), FLAC, MP3, AAC-LC (`.m4a`, `.aac`),
Ogg Vorbis, Opus, ALAC and IAMF (standalone `.iamf` or IAMF in MP4; Opus, FLAC or LPCM
inside) are supported (see [Audio Codecs](../listen/formats.md)). The format is
recognised from the file's contents. Loading stops playback of any previous file.

**Request:**

```json
{ "file_path": "/home/me/music/track.flac" }
```

For an IAMF file, `mix_presentation_id` picks one of its mixes; without it the one that fits
your speakers best plays.

**Response:** `200 OK`

```json
{
  "success": true,
  "file": "/home/me/music/track.flac",
  "status": "loaded",
  "sample_rate": 48000,
  "channels": 6,
  "channel_labels": ["M+030", "M-030", "M+000", "LFE1", "M+110", "M-110"],
  "total_frames": 14400000,
  "codec": "flac",
  "iamf": null
}
```

`channel_labels` says what each channel is, as an ITU-R BS.2051 label. The channels play on
the speakers at those positions (see [Any mix on any room](../room/any-mix.md)). It is
empty when the file's channel count has no usual meaning.

For IAMF, `codec` is `iamf/opus`, `iamf/flac` or `iamf/lpcm`. `channels` and
`channel_labels` are what the stream is rendered to for your speakers, and change with the
layout and with binaural processing (see
[Fitted to your speakers](../processing/iamf.md#fitted-to-your-speakers)). `iamf` says
how it is rendered:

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

`layout` is `binaural` for a mix made for headphones. `loudness_lkfs` is `null` when the
file doesn't say.

`400 Bad Request` with `{"error": "..."}` if the file is missing or not a supported format
(including IAMF streams with AAC-LC audio), or has no mix with the given id.

#### `POST /transport/load-url`

Play an HTTP(S) or Icecast stream (internet radio), or an audio file served over HTTP, in
any format `load-file` takes. The daemon fetches it, asking for ICY metadata, and the
call returns once the buffer has filled (or a few seconds after that, if the stream is
slow). Loading stops any file, input or other stream. Then call `POST /transport/play`.

**Request:**

```json
{ "url": "https://radio.example/stream.mp3", "buffer_ms": 2000 }
```

| Field | Meaning |
|-------|---------|
| `url` | `http` or `https` only |
| `buffer_ms` | Audio buffered before playing, and again after the buffer runs dry; 200–30000, default 2000 |

**Response:** `200 OK`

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

`400 Bad Request` for a URL that isn't `http`/`https` or a `buffer_ms` out of range;
`502 Bad Gateway` when the server can't be reached, answers with an error, or sends
something that isn't audio. A dropped connection is retried (0.5 s, doubling up to 8 s,
five attempts in a row); a stream with a `Content-Length` ends at its end instead. A
stream can't seek (`POST /transport/seek` returns `400`). See
[Internet radio and the play queue](../listen/streams-and-queue.md).

#### `GET /input/system`

Whether what the computer plays can be captured on the daemon's computer, and what is left
for the user to do. To play it, load the input `system`.

**Response:** `200 OK`

```json
{
  "available": true,
  "method": "virtual_output",
  "device": "Audio Ninja",
  "guidance": "While it plays, this computer has an output called “Audio Ninja”. …"
}
```

| `method` | Meaning |
|----------|---------|
| `virtual_output` | An output of Audio Ninja's own, there while it is captured (Linux) |
| `loopback` | What the default output plays; it goes on playing (Windows) |
| `virtual_device` | A virtual device that is installed, such as BlackHole (macOS) |
| `null` | It can't be captured; `device` is `null` too, and `guidance` says why |

See [What the computer plays](../listen/live-input.md#what-the-computer-plays).

#### `POST /transport/load-input`

Play a live input instead of a file: a line in, a turntable preamp, or what the computer
plays (the device `system`, see [`GET /input/system`](#get-inputsystem)). Loading stops any file. Then
call `POST /transport/play`.

**Request** (all fields optional):

```json
{ "device": "input_1", "sample_rate": 48000 }
```

| Field | Meaning |
|-------|---------|
| `device` | An id from `GET /input/devices` (`input_N`) or a device name, or `system`; otherwise the source chosen with `POST /input/select`, else the default input |
| `sample_rate` | Capture rate; otherwise 48 kHz, else 44.1 kHz (for `system`, also 96, 192 and 88.2 kHz) |

**Response:** `200 OK`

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

`400 Bad Request` with `{"error": "..."}` if the device is unknown, cannot record at the
rate, or hears an output that Audio Ninja plays on. Up to 8 channels are captured (stereo preferred).

While a live input plays:

- About 30 ms of audio is held between capture and output, plus the sinks' own latency
  (network sinks add their lead time).
- `GET /transport/playback-status` shows `"file": null` and a `live` object with
  `device`, `backlog_ms`, `overruns`, `underflows`, `slipped_frames` and `error`.
  `position` counts frames since playback started.
- Seeking is refused (`400`). Pause and stop hold the outputs; Play starts again with the
  newest audio.
- The input device and the outputs run on different clocks. The latency is kept steady by
  dropping or repeating single frames (`slipped_frames`).

#### `POST /transport/play`

Start or resume playback. After the end of a file, Play starts again from the top.

**Response:** `200 OK`, or `409 Conflict` with `{"error": "..."}` when no file is
loaded or the routed sinks cannot open (at the file's sample rate or any fallback rate).

#### `POST /transport/pause`

Pause playback, keeping the position.

**Response:** `200 OK`

#### `POST /transport/stop`

Stop playback and rewind to the start.

**Response:** `200 OK`

#### `POST /transport/seek`

Jump to a frame position (clamped to the file length).

**Request:**

```json
{ "position": 1440000 }
```

**Response:** `200 OK`, or `400 Bad Request` if no file is loaded.

#### `GET /transport/status`

Get transport state.

**Response:**

```json
{
  "state": "Playing",
  "file": "/home/me/music/track.flac",
  "live": null
}
```

States: `Stopped`, `Playing`, `Paused`. `file` is the loaded file and `live` the live input
device (see `POST /transport/load-input`); at most one is set.

#### `GET /transport/playback-status`

Get the loaded file and the audible position.

**Response:**

```json
{
  "mode": "FilePlayback",
  "file": "/home/me/music/track.flac",
  "position": 480000,
  "total_samples": 14400000,
  "sample_rate": 48000,
  "channels": 6,
  "iamf": null,
  "transport_state": "Playing",
  "underruns": 0,
  "output": "cpal: Built-in Audio",
  "timeline_error_ms": 0.6,
  "last_error": null
}
```

While a network stream is loaded, `stream` holds its state as in the `load-url` response
(`state` is `connecting`, `buffering`, `playing`, `reconnecting`, `ended` or `failed`),
and `total_samples` is `0`; otherwise `stream` is `null`.

`iamf` says how an IAMF file is rendered, as in the `load-file` response; `null` for anything
else.

`position` counts frames the output has actually played, so it tracks what you hear.
`total_samples` is the length in frames. `underruns` counts times the output ran out of audio.
`timeline_error_ms` is how far playback is behind its schedule (see `GET /stats/latency`); `null` unless
playing.

### Processing

#### `GET /processing`

Get the processing chain settings. Processing runs in this order: DRC → loudness → binaural → placing
the channels on the speakers → limiter (headroom) → volume → [bass management](#bass-management) for the
room's own speakers.

**Response:**

```json
{
  "loudness": null,
  "drc": null,
  "headroom_db": 3.0,
  "binaural": false,
  "volume_db": 0.0,
  "spread": "front"
}
```

#### `POST /processing`

Replace the settings. Omitted fields take their defaults (shown above), so send `volume_db` too unless
you mean full volume. Changes apply to playing audio immediately.

**Request:**

```json
{
  "loudness": "streaming_music",
  "drc": "music",
  "headroom_db": 6.0,
  "binaural": true,
  "volume_db": -12.0,
  "spread": "fill"
}
```

| Field | Values |
|---|---|
| `loudness` | `null`, `"television"` (−23 LUFS), `"streaming_music"` (−14), `"film_theatrical"` (−27), `"film_home"` (−20), or `{"custom": {"lufs": -16.0}}` (−40…0) |
| `drc` | `null`, `"speech"`, `"music"`, `"cinema"` |
| `headroom_db` | 0.1…20.0 |
| `binaural` | `true` downmixes to binaural stereo for headphones |
| `volume_db` | −80…0: playback volume, ramped over one block. −80 is silent. It comes after the limiter, and the test tone and calibration sweeps ignore it |
| `spread` | `"front"` plays stereo and mono on the front speakers only, `"fill"` on every speaker at the same total energy (see [Any mix on any room](../room/any-mix.md#stereo-in-a-surround-room)) |

**Response:** `200 OK` with the applied settings, or `400 Bad Request` with `{"error": "..."}`.

### Bass Management

Which speakers are small, their crossovers, and the gain of the LFE channel. What it does and how to
choose is in [Bass management](../room/bass-management.md).

#### `GET /bass`

**Response:**

```json
{
  "lfe_gain_db": 10.0,
  "speakers": [
    {"id": "FL", "name": "Front left", "size": "large", "crossover_hz": 80.0, "crossed_over": false},
    {"id": "SL", "name": "Side left", "size": "small", "crossover_hz": 100.0, "crossed_over": true}
  ],
  "subwoofers": [
    {"id": "LFE", "name": "Subwoofer", "level_db": -3.0, "delay_ms": 4.5,
     "levels": {"peak_db": -18.2, "rms_db": -24.1, "clipped": false}}
  ],
  "plays_on": ["LFE"],
  "other_speakers": []
}
```

| Field | Meaning |
|---|---|
| `speakers` | The main speakers of the layout in use. `crossed_over` is true while the bass of a small one goes elsewhere |
| `subwoofers` | `level_db` and `delay_ms` are its route's `trim_db` and `delay_ms` (set them with [`POST /routing`](#post-routing) or calibration); `null` while it is not wired by hand. `levels` is `null` while nothing is metered |
| `plays_on` | The speakers that play the LFE and the small speakers' bass right now: the subwoofers with an output, or without one the large front speakers. Empty when nothing is loaded, without a layout, with the headphone render, or when no speaker can take the bass |
| `other_speakers` | Settings of speakers that are only in other layouts |

#### `POST /bass`

Change some settings; what you leave out stays. They are saved, and go by speaker id, so they hold for
that speaker in every layout. A change while audio plays does not click.

**Request:**

```json
{
  "lfe_gain_db": 10,
  "speakers": [
    {"id": "SL", "size": "small", "crossover_hz": 100},
    {"id": "SR", "size": "small"}
  ]
}
```

| Field | Values |
|---|---|
| `lfe_gain_db` | −20…15, default 10. Use 0 when an AV receiver after Audio Ninja adds the 10 dB |
| `speakers[].id` | A main speaker of the layout in use or of a saved one |
| `speakers[].size` | `"large"` (default) or `"small"` |
| `speakers[].crossover_hz` | 40…250, default 80 |

**Response:** `200 OK` as `GET /bass`, or `400 Bad Request` with `{"error": "..."}` for a value out of
range, an unknown speaker, or a subwoofer among `speakers`.

### Now Playing

#### `GET /now-playing`

What is loaded, whatever it comes from:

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

`kind` is `file`, `stream`, `input` or `receiver` (a phone, an app or a music server). `title` is always
there while something is loaded: when nothing gives the track a name, it is the file's name, the
station's or the input's. A name given in the [play queue](#play-queue) goes before a file's own title.
What is not known is `null`, and so is everything when nothing is loaded. The `now_playing`
[live event](events.md) carries the same.

| Source | Title, artist, album | Cover |
|---|---|---|
| Files | tags (not IAMF) | in the file: FLAC, MP3, MP4/M4A, Ogg |
| Internet radio | the station's titles, or the tags in the audio | no |
| DLNA | from the app, or the tags in the audio | from the address the app gives, or in the audio |
| AirPlay | from the sender | from the sender |
| Sendspin (Music Assistant) | from the server | from the server |
| Snapcast | no | no |
| Live inputs | no | no |

#### `GET /now-playing/artwork`

The cover itself: a JPEG, PNG or WebP picture of at most 8 MiB and 5000 pixels a side. It needs the
API token like the rest, so a web page has to fetch it with the `Authorization` header and not name it in
an `<img>`. `?id=` asks for one picture: the answer never changes and can be kept. `404` when there
is no cover, or once another one plays.

### Calibration

Put a measurement microphone at the listening position, at ear height, pointing up. For each speaker
in turn, calibration listens to the room for 2 s and plays a log sweep a few times, then plays the
first speaker once more, while it records. The repeated sweeps show how far the microphone's clock
drifts from the outputs', and that drift is removed. The routes' trim, delay and EQ are bypassed while measuring, so the
bare speakers are measured.

#### `POST /calibration/start`

Starts measuring in the background. Every field is optional:

```json
{ "speakers": ["FL", "FR", "C", "LFE"], "input_device": "input_0", "sweep_seconds": 3, "level_db": -12, "repeats": 3 }
```

| Field | Values |
|---|---|
| `speakers` | Layout speakers, in measuring order; all of them by default |
| `input_device` | An id from `GET /input/devices` (`input_N`) or a device name; the default input otherwise. It must record at the outputs' sample rate |
| `sweep_seconds` | 1–10, default 3. Longer sweeps lift quiet speakers further out of the noise |
| `level_db` | −40 to −3 dBFS, default −12 |
| `repeats` | 1–5, default 3: sweeps of each speaker, to average. From 3 on, one spoiled by a sudden noise is left out |

**Response:** `202 Accepted` with the status. `409` if there is no layout, playback is running,
or a calibration is already running. `400` for an unknown or repeated speaker, a value out of
range, or a run of more than 10 minutes.

#### `GET /calibration/status`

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

`state` is `idle`, `measuring`, `analyzing`, `done`, `failed` (see `error`) or `cancelled`.

While it measures:

- `step` is `noise` (listening to the room before `current_speaker` plays), `sweep` (`sweep` says which
  one, from 1) or `check` (the first speaker once more).
- `mic` is what the microphone hears, in dBFS (RMS): `level_db` now, and `noise_db`, the room alone.

`request` is what the run was started with, defaults filled in. When the room is too noisy, the run
stops after the first speaker that is lost in it, with the reason in `error`. If louder sweeps could
help, `louder_db` is the level to try: send `request` again with that `level_db`. It is at most 6 dB
more, never above −3 dBFS, and leaves the microphone 1 dB of headroom.

The results give, for each speaker:

- `delay_ms` lines it up with the farthest speaker.
- `trim_db` brings it down to the quietest speaker; it is never a boost.
- `peq` cuts room peaks between 20 and 500 Hz (20–150 Hz for the LFE). Dips are left alone.
- `bands` has the signal-to-noise ratio by band: the speaker's level over the most that noise adds to
  its response there, after averaging. The bands the corrections use need 15 dB.
- `sweeps_used` counts the sweeps that were averaged. A sudden noise spoiled the others.

`arrival_ms` counts from an arbitrary common origin, so only differences between speakers mean
anything. `response` is the smoothed frequency response before correction. `warnings` names
speakers that were barely heard, and a first speaker that sounded different at the end.

#### `POST /calibration/apply`

Writes `delay_ms`, `trim_db` and `peq` into the measured speakers' routes and saves them. With
auto routing, each layout speaker is first routed to the same channel of the output it plays on.

**Response:** `200 OK` with the routing (as `GET /routing`). `409` if no calibration has finished
or a measured speaker has no route.

#### `GET /calibration/export`

The last result as a CamillaDSP configuration (`application/yaml`), for the speakers that play on
one output: `?sink=<id>`, or the one most measured speakers play on. `404` if no speaker plays on
that output, `409` as for `apply`.

#### `POST /calibration/cancel`

Stops a running calibration and silences the speakers. **Response:** `200 OK` with the status,
`409` if none is running.

### Statistics

#### `GET /stats`

Get system-wide statistics.

**Response:**

```json
{
  "total_speakers": 6,
  "online_speakers": 5,
  "transport_state": "Playing",
  "has_layout": true
}
```

#### `GET /stats/audio-levels`

Live levels measured by the engine, in dBFS. Silence (or nothing playing) reads `-120.0`.

**Response:**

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

The `*_db_*` fields and `per_speaker_db` are **peak** levels; a −20 dBFS sine reads −20.0
peak and about −23.0 RMS. `input` is the decoded file; `channels` are the channels of the
master sink, after processing and routing.

Once a layout is set, `speakers` and `per_speaker_db` have one entry per layout speaker,
in layout order. With manual routing they are measured after the speaker's trim and delay.
Without a layout, `per_speaker_db` falls back to one entry per output channel.

#### `GET /stats/latency`

Where the time goes between decoding audio and hearing it.

**Response:**

```json
{
  "output_latency_ms": 72.4,
  "timeline_error_ms": 0.6,
  "sinks": [
    {
      "id": "cpal:default",
      "master": true,
      "total_ms": 72.4,
      "stages": [
        { "name": "block", "ms": 21.3 },
        { "name": "queue", "ms": 41.1 },
        { "name": "device", "ms": 10.0 }
      ]
    }
  ],
  "min_ms": 0.0, "max_ms": 0.0, "mean_ms": 0.0, "stddev_ms": 0.0,
  "samples": [], "speaker_count": 0
}
```

- `stages` per sink: one engine block, the audio queued for the sink, `wait` (queued only to stay in
  time with a Bluetooth output that is one speaker), and the latency the device reports for its own
  buffer, or the one a Bluetooth output is taken to have. Network sinks will add their own stages.
- `output_latency_ms` is the master sink's total; `null` until a sink is open.
- `timeline_error_ms` is how far the master is behind (+) or ahead (−) of when its audio
  was due, while playing; `null` otherwise. Each sink's start is aligned when a run begins,
  and after that its drift is walked back by skipping or repeating single frames once it
  passes 0.3 ms, so a local device reads within a fraction of a millisecond. The sinks in
  `GET /sinks` (`active`) carry their own `timeline_error_ms` and `slipped_frames`.
- `min_ms`…`speaker_count` summarise network speakers' reported latencies; they stay zero
  until network sinks exist.

### Sinks & Routing

A **sink** is a destination for audio, named by a stable id:

| Id | Sink |
|---|---|
| `null` | Discards 2 channels at real-time pace |
| `null:<n>` | Discards `n` channels (1–64) at real-time pace; useful for testing a layout |
| `cpal:<device name>` | A local audio device, e.g. `cpal:default` or `cpal:hdmi:CARD=PCH,DEV=0` |

**Routing** decides which sink channel each layout speaker plays on:

- **Auto** (no routes): everything plays on the *default sink*. One with 1 to 8 channels is taken to
  have the usual speakers in WAVE order (5.1 is L R C LFE Ls Rs, 7.1 has its backs before
  its sides), and each layout speaker plays on its own channel there. A layout with other
  speakers goes in order, speaker 1 on channel 1. A 5.1 file on a stereo device folds down
  to stereo.
- **Manual**: each speaker is wired to a channel of a sink, with its own trim and delay.
  Speakers without a route are silent. Several sinks can be used at once; the first sink
  named in the routes is the *master*, which paces playback and defines the position.

Sinks open when a file is loaded or a test tone starts. A device opens with its default
channel count, or wider when routes use higher channels (an HDMI output defaults to 2
channels but opens with 6 when a 5.1 layout is routed to it).

#### `GET /sinks`

Sinks that can be opened, the default sink, and the sinks currently open.

**Response:**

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
        "max_channels": 8,
        "sample_rates": [44100, 48000, 88200, 96000, 192000]
      },
      "clock_domain": "cpal:hdmi:CARD=PCH,DEV=0",
      "is_default": false
    }
  ],
  "default_sink": "cpal:default",
  "active": [
    {
      "id": "cpal:hdmi:CARD=PCH,DEV=0",
      "channels": 6,
      "sample_rate": 48000,
      "queued_frames": 4800,
      "underruns": 0,
      "overruns": 0,
      "device_errors": 0,
      "master": true,
      "timeline_error_ms": 0.1,
      "slipped_frames": 12
    }
  ]
}
```

`channels` is the default channel count; routes may use up to `capabilities.max_channels`.
Sinks with the same `clock_domain` share a clock. `underruns` counts times a sink ran out of
audio; `overruns` counts frames dropped because a non-master sink was full.
`slipped_frames` is the number of single frames skipped (+) or repeated (−) in this run to
keep the sink on schedule as its clock drifts; `timeline_error_ms` is `null` unless playing.

`kind` is `local_device`, `null`, `snapcast`, `network_speaker`, `sendspin`, `aes67`,
`http_stream`, `dlna` or `cast`. `capabilities.stereo_zone` is `true` for sinks that play a stereo downmix of
the whole layout (HTTP streams, DLNA renderers, Google Cast devices, Bluetooth outputs); add those to
[`POST /zones`](#post-zones), not to routes.
A Snapcast client (`snapcast:<client id>`), a network speaker (`rtp:<speaker id>`) or a
Sendspin player (`sendspin:<player id>`) has one channel and is listed while it is
connected; routes to it are accepted while it is away, and it plays again when it
reconnects. The AES67 stream (`aes67`) has one channel per stream channel. See
[Snapcast speakers](../speakers/snapcast.md), [Network speakers](../speakers/network-speakers.md),
[Sendspin players](../speakers/sendspin.md) and [AES67 stream](../speakers/aes67.md).

Outputs of this computer also carry `local`: whether it is a Bluetooth output, how it is used
(`speakers`, `stereo_zone` or `one_speaker`), and the latency assumed for it.

```json
{ "id": "cpal:JBL Flip 5", "local": { "bluetooth": true, "use_as": "stereo_zone", "expected_latency_ms": 200 } }
```

`added_delay_ms`, next to `active`, is how much later everything plays to stay in time with a
Bluetooth output that is [one speaker](../speakers/bluetooth.md#as-one-speaker). An open sink's
`behind_ms` is how far a Bluetooth zone plays behind the room on purpose; its `timeline_error_ms` is
measured from there, so both show live drift only.

Network speakers and Snapcast clients also carry `codec`: what was chosen, what is really
sent, and what the speaker takes. `active` is `pcm` when a speaker cannot decode the chosen
codec.

```json
{ "id": "rtp:living-left", "codec": { "selected": "opus", "active": "opus", "available": ["pcm", "opus"] } }
```

Network speakers that ask for what they hear (`audio-ninja-speaker --mode`) are listed in
`listeners`, apart from the room's outputs, while they are connected:

```json
{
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

`mode` is `binaural` (the whole layout on headphones), `stereo_zone` (a stereo mix of it) or
`channel:<speaker id>`. `facing` is how far the listener is turned to the right of the front, in
degrees. `problem` says why it does not hear what it asked for, for example because the layout
has no such speaker. While a speaker asks for a mix, its sink has two channels and
`discrete_channels` is `false` (`stereo_zone` is `true` for a stereo mix only): it cannot be
wired to a layout speaker, and a route it already had waits. The `sinks` event carries
`listeners` too, without the counters. See
[Headphones and stereo mixes](../speakers/network-speakers.md#headphones-and-stereo-mixes).

#### `GET /sinks/active`

Only `active`, `added_delay_ms` and `listeners` of [`GET /sinks`](#get-sinks). It doesn't look for devices, so it is
cheap enough to read every second or two, as the app's Health view does.

```json
{ "active": [{ "id": "cpal:default", "timeline_error_ms": 0.1, "underruns": 0 }], "listeners": [] }
```

`active` is empty while no sink is open.

#### `POST /sinks/use`

Choose how an output of this computer is used. See [Bluetooth speakers](../speakers/bluetooth.md).

**Request Body:** fields that are left out stay as they are; `null` leaves them to the daemon.

```json
{ "sink_id": "cpal:JBL Flip 5", "use_as": "one_speaker", "bluetooth": true, "latency_ms": 240 }
```

- `use_as`: `speakers`, `stereo_zone` (Bluetooth outputs, and others with one or two channels) or
  `one_speaker` (Bluetooth outputs only).
- `bluetooth`: whether it is one, where the daemon cannot tell.
- `latency_ms`: from sending it audio until it is heard, 0 to 350.

**Response:** the output as in `GET /sinks`, and for one speaker what that costs:

```json
{
  "sink": { "id": "cpal:JBL Flip 5", "local": { "bluetooth": true, "use_as": "one_speaker", "latency_ms": 240, "expected_latency_ms": 240 } },
  "warning": "While JBL Flip 5 is one speaker, everything plays about 240 ms later to stay in time with it, and its sync can wander."
}
```

Takes effect at once, with a short gap if the output is open. An output that becomes one speaker
leaves the zones. Returns `400` if it cannot be used like this, `404` if it is not there, and `409`
while speakers are wired to an output that is to be a zone. The choice is saved.

#### `POST /sinks/codec`

Choose what a network speaker or Snapcast client is sent: `pcm` (the default), `flac`
(Snapcast only) or `opus`. The speaker need not be connected. While playing, its stream
restarts with the new codec after a short gap. The choice is saved.

**Request Body:**

```json
{ "sink_id": "rtp:living-left", "codec": "opus" }
```

**Response:**

```json
{
  "sink_id": "rtp:living-left",
  "codec": { "selected": "opus", "active": "opus", "available": ["pcm", "opus"] }
}
```

Returns `400` for a codec the sink does not take or a sink without a choice of codec, and
`404` for an unknown sink or when that kind of speaker is off in this daemon. See
[Network speakers](../speakers/network-speakers.md#save-bandwidth-opus) and
[Snapcast speakers](../speakers/snapcast.md#save-bandwidth-flac-and-opus).

#### `POST /sinks/default`

Choose the sink auto routing plays to. `POST /output/select` also sets it, to the selected
device.

**Request Body:**

```json
{ "sink_id": "cpal:default" }
```

Returns `404` for an unknown sink and `409` if it cannot open at the current sample rate
(the previous sink stays in use).

#### `GET /routing`

**Response:**

```json
{
  "mode": "manual",
  "routes": [
    { "speaker_id": "SL", "sink_id": "cpal:hdmi:CARD=PCH,DEV=0", "channel": 4, "trim_db": -2.0, "delay_ms": 3.5 }
  ],
  "speakers": ["FL", "FR", "C", "LFE", "SL", "SR"],
  "default_sink": "cpal:default"
}
```

#### `POST /routing`

Replace all routes. An empty list returns to auto routing. Changes apply while playing,
keeping the position.

**Request Body:**

```json
{
  "routes": [
    { "speaker_id": "FL", "sink_id": "null:8", "channel": 0 },
    { "speaker_id": "SL", "sink_id": "null:8", "channel": 4, "trim_db": -2.0, "delay_ms": 3.5 }
  ]
}
```

| Field | Values |
|---|---|
| `speaker_id` | A speaker in the current layout; each speaker at most once |
| `sink_id` | A sink from `GET /sinks` |
| `channel` | Zero-based, below the sink's `max_channels` |
| `trim_db` | −60 to +12, default 0 |
| `delay_ms` | 0 to 500, default 0 |
| `peq` | Optional list of up to 10 EQ bands `{ "freq_hz": 63, "gain_db": -6.5, "q": 4 }`: frequency 20–20 000 Hz, gain −24 to +12 dB, Q 0.1–20. Applied before trim and delay; omitted when empty |

Returns the new routing. `400` for an invalid route (with the reason in `error`), `409` if no
layout is set or a sink cannot open. Setting a new layout drops routes for speakers it no
longer has.

#### `POST /routing/test-tone`

Play a 1 kHz tone at −20 dBFS on one speaker, through its route (trim and delay included),
to check the wiring. Send `null` to stop it. A loaded file keeps its position.

**Request Body:**

```json
{ "speaker_id": "SL" }
```

Returns `404` for a speaker not in the layout, `409` while playing, and `400` in auto mode
when the speaker's index has no channel on the default sink.

### Live Events

#### `GET /api/v1/events` (WebSocket)

Upgrades to a WebSocket that pushes state changes as JSON events with `type` and `seq`:
`transport`, `position` (≤ 4 Hz while playing), `meters` (1–20 Hz, opt-in), `sinks`,
`speakers`, `calibration`, `config`, `queue`, `receivers` and `now_playing`. Each topic's
current state is sent on subscribe.

**Query Parameters:**

- `topics` (optional): comma-separated topics; default is all but `meters`
- `meter_hz` (optional): meter rate, 1–20, default 10

```json
{ "type": "transport", "seq": 42, "ts_ms": 1767225600123, "data": { "transport_state": "Playing" } }
```

Change topics with `{"type": "subscribe", "topics": ["transport", "meters"], "meter_hz": 20}`.
An unknown topic or `meter_hz` in the query returns `400`; more than 64 clients get `503`. A
`heartbeat` arrives every 15 s. See [Live Events](events.md) for every event and message.

### Play queue

Files and stream URLs played one after another. When an item the queue started reaches
its end, the next one loads and plays; a radio station never ends, so the queue stays on
it until you skip. Something loaded with `load-file`, `load-url` or `load-input` is not
part of the queue. The queue is kept in the setup file and survives a restart, without
starting to play.

#### `GET /queue`

```json
{
  "items": [
    { "id": "5bf4571a-…", "file": "/home/me/music/one.flac", "title": "One" },
    { "id": "9bcd12c4-…", "url": "https://radio.example/stream.mp3" },
    { "id": "c0a1f2c4-…", "library": "music/An Album/01 Song.flac", "title": "Song" }
  ],
  "current": "5bf4571a-…",
  "current_index": 0
}
```

#### `POST /queue`

Add a file (a path on the daemon's computer) or an `http`/`https` URL. Exactly one of
`file` and `url`; `title` is optional, `position` (0 = first) defaults to the end.

```json
{ "url": "https://radio.example/stream.mp3", "title": "Morning radio", "position": 0 }
```

`201 Created` with `{"item": …, "queue": …}`; `400` without exactly one of `file` and
`url`, or for a URL that isn't `http`/`https`; `409` past 10000 items. A missing file is
only found when it is played.

#### `DELETE /queue/{id}`

Remove an item; `404` if there is none. Removing the current item lets it play on, and
the queue doesn't move on from it. `DELETE /queue` clears the whole queue.

#### `POST /queue/move`

```json
{ "id": "9bcd12c4-…", "to": 0 }
```

Moves the item to position `to` (past the end means last); `404` for an unknown id.

#### `POST /queue/play`, `POST /queue/next`, `POST /queue/previous`

Load and play an item: `play` takes an optional `{"id": "…"}` (default: the current item,
else the first), `next` the one after the current item, `previous` the one before (the
first plays again). They answer `{"playing": item, "queue": …}`, `409` when there is no
such item (an empty queue, or `next` at the end), `404` for an unknown `id`, and `502`
when the item can't be loaded (a missing file, an unreachable stream).

### Music library

Folders of the daemon's computer to browse, and files sent to it. See
[Music library and uploads](../listen/music-library.md).

Files are named by **library path**: `<folder id>/<sub folder>/<file>`, as answers give it.
`uploads` is the uploads folder. A path of the daemon's file system, `..`, or a hidden name is
`400`; anything not in the library, or that a symbolic link leads out of its folder, is `404`.
A queued library track is checked again when it plays.

#### `GET /library?path=music/An Album`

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

Without `path`, the library's folders. `title` is the file's name when it has no title tag.
`status` is `unread` when the tags are not read yet (a very large folder during the first
scan: ask again) and `unreadable` when the file does not open as audio. `truncated` is true
when a folder holds more than 10000 folders or tracks.

#### `POST /library/queue`

```json
{ "path": "music/An Album", "position": 0, "play": true }
```

Queue a track, or every track in a folder and the folders inside it. `position` defaults to
the end; `play` starts the first of them. `201 Created` with `{"items": […], "queue": …}`;
`409` for more than 1000 tracks or a full queue, `415` for a file that does not open as audio,
`502` when they are queued but the first can't be played.

#### `POST /library/upload?name=song.flac`

The body is the file itself (`application/octet-stream`), not a form. `201 Created` with
`{"track": …}`, whose `path` can be queued. A name that is taken gets a number.

| Answer | Why |
|---|---|
| `400` | `name` is not a plain file name, or the upload broke off |
| `403` | Uploads are off, or the daemon has no folder for them (`--no-config`) |
| `408` | Nothing arrived for 30 seconds |
| `413` | Larger than `max_file_mb`. With a `Content-Length`, this is answered before the body is read, and the connection closes: check the size first |
| `415` | Not an accepted extension, not audio inside, a compressed body (`Content-Encoding`), or a form |
| `429` | Four uploads are running already |
| `507` | No room: the other uploads are in the queue or playing, or the disk is full |

`DELETE /library/uploads/{name}` deletes an upload: `204`, or `409` while it is playing or in
the queue.

#### `GET /library/folders`

```json
{
  "folders": [
    { "id": "music", "name": "Music", "path": "/home/me/Music", "available": true },
    { "id": "usb", "name": "USB", "path": "/media/me/USB/music", "available": false, "error": "…" }
  ],
  "uploads": {
    "enabled": true, "available": true, "path": "/home/me/.local/share/audio-ninja/uploads",
    "max_file_mb": 500, "max_total_mb": 5000, "keep_days": 30,
    "files": 3, "used_bytes": 94371840,
    "extensions": ["aac", "flac", "iamf", "m4a", "mp3", "mp4", "oga", "ogg", "opus", "wav"]
  },
  "index": { "scanning": false, "tracks": 1204 }
}
```

#### `POST /library/folders`

```json
{ "path": "/home/me/Music", "name": "Music" }
```

Add a folder of the daemon's computer; `name` is optional. `201 Created` with the folder and
its `id`; `400` unless it is the full path of a readable folder that is not a whole drive;
`409` when it overlaps one that is there. `DELETE /library/folders/{id}` takes it out (its
files stay). The `config` event follows both.

#### `POST /library/uploads`

```json
{ "enabled": true, "max_file_mb": 200, "max_total_mb": 2000, "keep_days": 0 }
```

Change what you send; the rest stays. Answers like `GET /library/folders`. The uploads folder
itself can only be moved in the setup file.

#### `POST /library/rescan`

Read the tags of new and changed files now: `202 Accepted`. The daemon does this by itself at
start and when a folder is added.

### Streams & stereo zones

A **stereo zone** is a sink that can only play stereo (an HTTP stream, a DLNA renderer
or a Google Cast device). It never gets speakers routed to it one by one: it always plays the whole
layout folded into two channels (fronts at full level, centre and same-side surrounds and
heights at −3 dB, subwoofers left out). Each speaker's side and level come from its
BS.2051 label, or from its position when it has none, so custom speaker ids work too. Zones play next to
the routed speakers, or next to the
default sink in auto routing. See [HTTP audio streams](../speakers/http-stream.md).

#### `GET /zones`

```json
{ "zones": ["http:kitchen"] }
```

#### `POST /zones`

Replace the zones (an empty list removes them all). Applies while playing.

**Request Body:**

```json
{ "zones": ["http:kitchen"] }
```

Returns `400` for an unknown sink, a sink that is not a stereo zone, or one listed twice,
and `409` if a sink cannot open. Saved in the setup, with any DLNA renderers and
Google Cast devices in the zones.

Both answers add `warnings` when a zone may not play:

```json
{ "zones": ["dlna:RINCON_000E58A0B1C201400_MR"],
  "warnings": ["Kitchen: the daemon listens on this computer only, so the renderer cannot fetch the stream; …"] }
```

#### `GET /streams`

The HTTP audio streams (`http:<name>` sinks). Each lists its paths with the stream's share
token, and full URLs built from the request's `Host` header. Anyone with a URL can listen.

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
      "paths": {
        "wav": "/stream/http:kitchen.wav?t=4f1c…",
        "l16": "/stream/http:kitchen.l16?t=4f1c…",
        "flac": "/stream/http:kitchen.flac?t=4f1c…"
      },
      "urls": { "wav": "http://192.168.1.20:8080/stream/http:kitchen.wav?t=4f1c…", "l16": "…", "flac": "…" }
    }
  ]
}
```

`buffer_ms` is how much the players are expected to buffer. Audio goes out up to 200 ms
early to make up for it (`compensated_ms`); the rest, `latency_ms`, is how long after the
other outputs the stream is heard. The open sink reports the same value as its
`device_latency_ms` in `GET /sinks` (`active`).

#### `POST /streams`

Make a stream; saved in the setup.

```json
{ "name": "kitchen", "buffer_ms": 1000 }
```

`name` is 1–32 of `a-z`, `0-9`, `-` and `_`; `buffer_ms` is 0–30000 (default 1000).
Returns `201` with the stream, `400` for an invalid name or buffer, `409` if the name exists.

#### `DELETE /streams/{name}`

Remove a stream; it leaves the zones and its listeners' connections end. `204`, or `404`.

#### `GET /stream/{sink-id}.{wav|l16|flac}?t=<token>`

The stream itself, outside `/api/v1`. The stream token `t` is its only access check (no
bearer token), so speakers the daemon instructs can fetch it; `403` for a missing, wrong or
expired token, `404` for an unknown stream or format. `HEAD` returns the headers only.

| Format | `Content-Type` | Contents |
|---|---|---|
| `wav` | `audio/wav` | 16-bit PCM WAV; the sizes are set to "unknown" |
| `l16` | `audio/L16;rate=48000;channels=2` | raw 16-bit big-endian PCM, no header |
| `flac` | `audio/flac` | 16-bit FLAC |

While nothing plays the stream carries silence, so players keep the connection. When the
engine changes sample rate, connections end and players reconnect at the new rate. MP3 is
not offered: there is no permissively licensed encoder.

### DLNA renderers

DLNA/UPnP renderers (Sonos included) found by SSDP, or saved in the setup, are stereo-zone
sinks `dlna:<udn>` (kind `dlna`). Put one in the zones to play the layout on it: the daemon
points it at its own HTTP stream with `SetAVTransportURI` and `Play`, and sends `Stop` a few
seconds after the zone closes. Renderers on other devices can only fetch their stream when
the daemon listens beyond loopback (`--bind 0.0.0.0`). See
[DLNA and Sonos speakers](../speakers/dlna.md). Tested in simulation only.

#### `GET /dlna`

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
      "address": "192.168.1.20",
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

`state` is `idle`, `starting`, `playing` or `error` (with `last_error`). `buffer_ms` is how
much the renderer buffers (default 2000); `latency_ms` is the part not made up by sending
early, as for streams. `warning` appears when the daemon listens on loopback only.

#### `POST /dlna/search`

Search now (about 3 s) and return the same as `GET /dlna`. `409` if DLNA is off.

#### `GET /dlna/{udn}`

One renderer; `404` if unknown.

#### `POST /dlna/{udn}`

Set its buffering or format; saved in the setup. A renderer in use reopens with the new
latency, or restarts with the new format.

```json
{ "buffer_ms": 2500, "format": "wav" }
```

`buffer_ms` is 0–30000; `format` is `flac`, `wav`, `l16` or `auto`. `400` otherwise.

#### `GET /dlna/{udn}/volume`, `POST /dlna/{udn}/volume`

The renderer's own volume, 0–100 (UPnP RenderingControl): `{ "volume": 40 }`. `400` above
100, `502` if the renderer does not answer or has no volume control.

### Google Cast devices

Google Cast speakers, displays and speaker groups found by mDNS, or saved in the setup, are
stereo-zone sinks `cast:<device_id>` (kind `cast`). Put one in the zones to play the layout on it: the
daemon starts Google's Default Media Receiver there and has it load its own HTTP stream, and
stops it a few seconds after the zone closes. Devices can only fetch their stream when the
daemon listens beyond loopback (`--bind 0.0.0.0`). See
[Google Cast speakers](../speakers/google-cast.md). Tested in simulation only.

#### `GET /cast`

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
      "address": "192.168.1.30:8009",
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

`state` is `idle`, `starting`, `playing`, `paused` (from another app), `taken_over` (something else
plays on it, or it was stopped from another app) or `error`; the last two come with `last_error`.
`buffer_ms` is how much the device buffers (default 3000, a guess); `latency_ms` is the part not
made up by sending early, as for streams. `warning` appears when the daemon listens on loopback
only.

#### `POST /cast/search`

Listen for devices now (about 3 s) and return the same as `GET /cast`. `409` if Google Cast is off.

#### `GET /cast/{device_id}`

One device; `404` if unknown.

#### `POST /cast/{device_id}`

Set its buffering or format; saved in the setup. A device in use reopens with the new latency,
or loads the stream again in the new format.

```json
{ "buffer_ms": 4500, "format": "flac" }
```

`buffer_ms` is 0–30000; `format` is `wav`, `flac` or `auto` (WAV). `400` otherwise.

#### `POST /cast/{device_id}/start`

Play on a device in the zones again, in place of whatever runs on it now. This is the way back
from `taken_over`; taking the device out of the zones and putting it back does the same. `409` if
it is not in the zones, or nothing has played yet.

#### `GET /cast/{device_id}/volume`, `POST /cast/{device_id}/volume`

The device's own volume, 0–100: `{ "volume": 40 }`. `400` above 100, `502` if the device does not
answer or its volume is fixed.

### Receivers

What phones and apps can play to. All are off until turned on. A receiver listens on a port of
its own, without a token, for devices on the local network; the API is not on that port. The
ones so far are `dlna` (a UPnP MediaRenderer), `airplay` (an AirPlay 1 speaker, unencrypted
senders only), `sendspin` (a player for Sendspin servers such as Music Assistant) and
`snapcast` (a client of a Snapcast server; it connects to the server and does not listen). See
[Play from your phone](../listen/receivers.md) and
[Play from Music Assistant or Snapcast](../listen/music-servers.md). Tested in simulation only.

#### `GET /receivers`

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
    {
      "id": "airplay",
      "label": "AirPlay 1",
      "enabled": false,
      "state": "off",
      "name": "Audio Ninja",
      "port": 49220
    }
  ]
}
```

`active` is who sends what is playing or paused, or `null`. `sender.name` and the track's
fields are there when the app gives them. `state` is `off`, `waiting` (on, nobody is sending),
`active` or `error` (on, but it could not start: see `last_error`). `warning` appears when it
runs but apps may not find it, or when the last AirPlay sender could not play (it wanted
encryption, for example), or while `snapcast` is not connected to its server.

`snapcast` also has `server`, the server it is set to play from (absent when it looks for one on
the network), and `connected_to`, the one it is connected to now. It has no `address`, and its
`port` is the server's.

#### `POST /receivers`

What happens when a sender starts while something plays: `last_wins` (it takes over, the
default) or `keep_playing` (it is refused). Saved; returns the same as `GET /receivers`.

```json
{ "policy": "keep_playing" }
```

#### `GET /receivers/{id}`

One receiver; `404` if there is no such receiver.

#### `POST /receivers/{id}`

Turn it on or off, or change its name, port or server. Every field is optional, and all are
saved. A change of name, port or server restarts it, which stops what it plays.

```json
{ "enabled": true, "name": "Living room", "port": 49210 }
```

`server` is only for `snapcast`: the server to play from, as `host` or `host:port`. An empty one
makes it look for a server on the network.

```json
{ "enabled": true, "server": "192.168.1.5" }
```

Returns the receiver. `400` for a name that is empty or over 64 characters, port 0, a `server`
that is not a host, or one for another receiver; `409` if it cannot start (it cannot listen on
the port, for example), and everything stays as it was.

#### `POST /receivers/{id}/pairing`

Pair a server with `sendspin`, or choose whether servers that are not paired may play (saved).
Both fields are optional. `404` for a receiver without pairing, `409` while it is off.

```json
{ "open": true, "unpaired_access": false }
```

Returns the receiver, which has `pairing` (also in the `receivers` event):

```json
{
  "unpaired_access": false,
  "open": true,
  "code": "123456",
  "wrong_codes": 0,
  "servers": [{ "id": "…", "name": "Music Assistant", "connected": true }]
}
```

`open` lasts five minutes, or until a server is paired; `false` stops it. `code` is there once a
server asks for it: type it into the server. After a wrong one it changes and `wrong_codes` goes
up. `waiting` names a server that asked while pairing was not open, and `just_paired` the one
paired last. `servers` is empty while the receiver is off.

#### `GET /receivers/{id}/pairing/token`

`{ "token": "SP:0…" }`: a server that is given it pairs without a code, at any time.

#### `DELETE /receivers/{id}/pairing/{server}`

Forget a paired server, by the `id` in `servers`. Returns the receiver.

### Home Assistant (MQTT)

The connection to the MQTT broker that Home Assistant uses. Off until a broker is set. See
[Home Assistant](../home-assistant.md).

#### `GET /mqtt`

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

`state` is `off`, `connecting` (it keeps trying; `last_error` says why it failed last) or `connected`.
The password is never shown, only whether there is one.

#### `POST /mqtt`

Set the broker and the login; saved in the setup, the password in a file of its own. What is left out
stays as it is, and an empty text sets a value back to its default. Returns the same as `GET /mqtt`, at
first `connecting`.

```json
{ "broker": "homeassistant.local:1883", "username": "audio-ninja", "password": "…" }
```

`"broker": ""` turns it off and takes the device out of Home Assistant. When the broker or the user name
changes, the stored password is forgotten unless a new one is given. `400` for an address, topic or
login that cannot be used, and for a password without a user name; `500` if the password could not be
saved.

## Audio Output

The daemon plays to the sinks chosen by routing (see [Sinks & Routing](#sinks--routing)).
`--output` picks the default sink at startup:

```bash
audio-ninja-daemon --output auto   # the default device, or the null sink if it cannot open (default)
audio-ninja-daemon --output cpal   # the default device; loading fails if it cannot open
audio-ninja-daemon --output null   # the null sink (headless, testing)
```

### Time sync for network speakers

`--timesync-port <port>` answers clock-sync requests on that UDP port (on the `--bind`
address, or on `--speaker-bind` when `--speaker-port` is given). It is off by default. Network speakers
use it to learn the daemon's clock, so
they can play each block at its presentation time. See [Sync](../speakers/sync.md).

```bash
audio-ninja-daemon --timesync-port 9123
```

### Snapcast speakers

`--snapcast-port <port>` makes the daemon a Snapcast server (on `--snapcast-bind`,
`0.0.0.0` by default, so speakers on the network can reach it). Each snapclient that
connects is a one-channel sink. The server is announced over mDNS unless `--no-mdns` is
given. See [Snapcast speakers](../speakers/snapcast.md).

```bash
audio-ninja-daemon --snapcast-port 1704
```

### Network speakers

`--speaker-port <port>` accepts `audio-ninja-speaker` speakers on that UDP port (on
`--speaker-bind`, `0.0.0.0` by default). It needs `--timesync-port`. Each speaker is a
one-channel sink `rtp:<speaker id>`. The port is announced over mDNS as
`_audio-ninja._udp` unless `--no-mdns` is given. See
[Network speakers](../speakers/network-speakers.md).

```bash
audio-ninja-daemon --speaker-port 4850 --timesync-port 4851
```

### Sendspin players

`--sendspin-port <port>` makes the daemon a Sendspin server on that TCP port (on
`--sendspin-bind`). Each connected player is a one-channel sink `sendspin:<player id>`.
See [Sendspin players](../speakers/sendspin.md).

#### `GET /sendspin/players`

The players, and how pairing them goes. `enabled` is `false` without `--sendspin-port`.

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

`forgot`: the player no longer knows its pairing. `pairing` is there while it is being paired:
`waiting` (perhaps with a `message` from the player), `enter_code`, `checking` or `failed` with a
`reason`. `dynamic` codes are shown or spoken by the player now, others are printed on it.

#### `POST /sendspin/players/{id}/pairing`

`{}` asks the player for a code; then send it as `{ "code": "123-456" }`. `{ "token": "SP:0…" }`
needs no code. Returns the player. `409` when it can't be paired that way or not now.

#### `DELETE /sendspin/players/{id}/pairing`

Stop pairing it. `204`.

#### `DELETE /sendspin/players/{id}`

Give up its pairing. `204`, or `404` if it was not paired.

### HTTP audio streams

`--http-stream <name>` (repeatable) serves the stereo-zone sink `http:<name>` at
`/stream/http:<name>.wav|.l16|.flac`; the URL with its token is logged at startup. Streams
made with `POST /streams` are saved in the setup instead. See
[HTTP audio streams](../speakers/http-stream.md).

```bash
audio-ninja-daemon --bind 0.0.0.0 --http-stream kitchen
```

### DLNA renderers

The daemon searches for DLNA/UPnP renderers with SSDP when it starts and every minute;
`--no-dlna-search` turns that off (saved renderers still work). See
[DLNA and Sonos speakers](../speakers/dlna.md).

### Google Cast devices

The daemon looks for Google Cast devices with mDNS while it runs; `--no-cast-search` turns that
off (saved devices still work). See [Google Cast speakers](../speakers/google-cast.md).

### AES67 stream

`--aes67-dest <group:port>` sends the AES67 stream, the sink `aes67`. See
[AES67 stream](../speakers/aes67.md).

#### `GET /aes67`

The stream and its PTP clock. When the daemon was started without `--aes67-dest`, the
response is only `{"enabled": false}`.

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
  "sdp": "v=0\r\no=- 3975785412 1 IN IP4 192.168.1.20\r\n..."
}
```

`ptp.role` is `listening` (no time yet), `leading` (this daemon is the grandmaster) or
`following`. While it is not synced, the stream sends nothing.

Building with device support on Linux needs the ALSA headers (`libasound2-dev` on Debian/Ubuntu,
`alsa-lib-devel` on Fedora). Build without it using `cargo build -p audio-ninja-daemon --no-default-features`.

### Known limitations

- When a sink cannot run at the file's sample rate (AES67 runs only at 48 or 96 kHz, Sendspin at 44.1 or
  48 kHz), the file is resampled to the first of 48, 44.1 and 96 kHz that every routed sink accepts. The
  open sinks' `sample_rate` shows the rate in use. Files play at their own rate whenever the sinks allow it.
- Sinks on different devices run on different clocks and drift apart over long playback; the master sink
  paces playback and the others drop audio when full (counted as `overruns`). Each sink follows the
  schedule by skipping or repeating single frames (`slipped_frames`), at most 4 every 100 ms; a slip is
  a one-sample discontinuity, much quieter than a dropout but not the seamless correction resampling at
  a varying ratio would give.
- Files with a channel count that has no usual meaning (9 channels, say) have no positions: channel 1
  plays on the layout's first speaker, and so on. Without a layout, the same goes for sinks with more
  than 8 channels, as long as the file fits.
- Devices are matched by name; on Linux, ALSA names (`hdmi:CARD=PCH,DEV=0`) can change when hardware changes.
- Loudness normalization measures each file as it plays: the gain settles within a few seconds of the
  start of a track (see [Loudness](../sound/loudness.md)).
- A live input is captured from a device or an output, not from one application. It has not
  been tested with real capture hardware yet.
- Binaural rendering uses a spherical-head model, not measured HRTFs: left and right are clear,
  front/back and elevation are weak (see [Binaural rendering](../sound/headphones.md)).

## Error Responses

All endpoints may return standard HTTP error codes:

- `400 Bad Request`: Invalid request parameters
- `401 Unauthorized`: The API token is missing or wrong (see [Authentication](#authentication))
- `404 Not Found`: Resource not found
- `409 Conflict`: The request conflicts with the engine's state (e.g. Play with no file loaded)
- `500 Internal Server Error`: Server error
- `501 Not Implemented`: Feature not yet implemented

Error response format:

```json
{
  "error": "Error description"
}
```

## CORS

Requests from the daemon's own computer don't need the token by default, so browsers are limited to
known origins. Requests from the desktop app (`tauri://localhost`, or `http://tauri.localhost` on
Windows) and from native clients that send no `Origin` header, such as the CLI or `curl`, are accepted.
So are requests from the app that the daemon serves at `/`: their `Origin` is the address they are sent
to. That address has to be an IP address or a local name (no dot, or ending in `.local`, `.localhost`,
`.lan`, `.internal` or `.home.arpa`), so that a public web site can't pretend to be the daemon with a
DNS record that points at it. A request from any other web page gets `403 Forbidden`.

To call the API from another browser origin, such as a local dev server, start the daemon with
`--allow-origin`, once per origin:

```bash
audio-ninja-daemon --allow-origin http://localhost:5173
```

## Content Type

All requests and responses use `application/json` unless otherwise specified.

## Examples

### Using curl

```bash
# Get daemon status
curl http://127.0.0.1:8080/api/v1/status

# List the outputs, network speakers included
curl http://127.0.0.1:8080/api/v1/sinks

# Set stereo layout
curl -X POST http://127.0.0.1:8080/api/v1/layout \
  -H "Content-Type: application/json" \
  -d '{"preset": "stereo"}'

# Load a file and start playback
curl -X POST http://127.0.0.1:8080/api/v1/transport/load-file \
  -H "Content-Type: application/json" \
  -d '{"file_path": "/path/to/track.wav"}'
curl -X POST http://127.0.0.1:8080/api/v1/transport/play

# Route a 5.1 layout to the first six channels of a device, then check SL
curl -X POST http://127.0.0.1:8080/api/v1/layout \
  -H "Content-Type: application/json" -d '{"preset": "5.1"}'
curl http://127.0.0.1:8080/api/v1/sinks
curl -X POST http://127.0.0.1:8080/api/v1/routing \
  -H "Content-Type: application/json" \
  -d '{"routes": [
        {"speaker_id": "FL",  "sink_id": "cpal:hdmi:CARD=PCH,DEV=0", "channel": 0},
        {"speaker_id": "FR",  "sink_id": "cpal:hdmi:CARD=PCH,DEV=0", "channel": 1},
        {"speaker_id": "C",   "sink_id": "cpal:hdmi:CARD=PCH,DEV=0", "channel": 2},
        {"speaker_id": "LFE", "sink_id": "cpal:hdmi:CARD=PCH,DEV=0", "channel": 3},
        {"speaker_id": "SL",  "sink_id": "cpal:hdmi:CARD=PCH,DEV=0", "channel": 4},
        {"speaker_id": "SR",  "sink_id": "cpal:hdmi:CARD=PCH,DEV=0", "channel": 5}
      ]}'
curl -X POST http://127.0.0.1:8080/api/v1/routing/test-tone \
  -H "Content-Type: application/json" -d '{"speaker_id": "SL"}'
curl -X POST http://127.0.0.1:8080/api/v1/routing/test-tone \
  -H "Content-Type: application/json" -d '{"speaker_id": null}'

# Watch position and levels
curl http://127.0.0.1:8080/api/v1/transport/playback-status
curl http://127.0.0.1:8080/api/v1/stats/audio-levels

# Get statistics
curl http://127.0.0.1:8080/api/v1/stats
```

### Using the CLI

```bash
audio-ninja status
audio-ninja sinks list
audio-ninja layout set stereo
audio-ninja transport play
audio-ninja stats
```

### Using JavaScript/fetch

```javascript
// Get daemon status
const response = await fetch('http://127.0.0.1:8080/api/v1/status');
const status = await response.json();
console.log(status);

// Set layout
await fetch('http://127.0.0.1:8080/api/v1/layout', {
  method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ preset: 'stereo' })
});

// Start playback
await fetch('http://127.0.0.1:8080/api/v1/transport/play', {
  method: 'POST'
});
```
