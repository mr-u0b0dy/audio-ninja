---
title: Entities and MQTT topics
---

Everything Audio Ninja shows in [Home Assistant](../home-assistant.md), and the MQTT topics behind it. Other programs can
use the topics too, without Home Assistant.

## Entities

| Entity | Kind | What it does |
|---|---|---|
| Playback | Sensor | `playing`, `paused` or `stopped`. Its attributes hold the track, the volume, the source and the list of sources |
| Play, Pause, Stop | Buttons | As in the app. **Play** starts the [play queue](../listen/queue.md) when nothing is loaded |
| Volume | Number, 0 to 100 % | Audio Ninja's volume, for everything it plays. 100 % is full (0 dB), 0 % is silent |
| Source | Select | **Play queue**, and each live input of the daemon's computer. Choosing one plays it |
| Shuffle | Switch | [Mixes the play queue](../listen/queue.md#shuffle-and-repeat) |
| Repeat | Select | `off`, `all` for the whole play queue, or `one` for the current item |
| … receiver | Switches | One for each [receiver](../listen/receivers.md): DLNA, AirPlay 1, Snapcast and Sendspin |
| Title, Artist | Sensors | What plays, as the app shows it. The album is an attribute of **Playback** |
| Cover | Image | The cover of what plays. "Unavailable" when there is none, or it is over 1 MB |
| Sync error | Sensor (diagnostic) | How far the main output is behind (+) or ahead (−) of the clock, in ms |
| Underruns | Sensor (diagnostic) | How often the outputs in use ran out of audio |

- **Source** reads "unknown" while something plays that can't be chosen there, such as a file you opened in the app or a
  phone that plays through a receiver. The `source` attribute of **Playback** still says what it is.
- **Shuffle** and **Repeat** need a version [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about).
- The two diagnostic sensors change at most every 10 seconds, to keep Home Assistant's history small.
- When the daemon stops or loses the network, everything reads "unavailable".

## Topics

Each starts with the base topic, `audio-ninja` unless you change it, so the state is at `audio-ninja/state`.

| Topic | Payload |
|---|---|
| `/availability` | `online` or `offline` |
| `/state` | `playing`, `paused`, `stopped` |
| `/attributes` | JSON: `media_title`, `media_artist`, `media_album_name`, `volume_level` (0 to 1), `source`, `source_list`, `shuffle` (true or false), `repeat` |
| `/title`, `/artist` | Text. `None` if there is none |
| `/cover` | The picture itself (JPEG, PNG or WebP). Empty if there is none |
| `/cover/availability` | `online` if there is a cover, otherwise `offline` |
| `/volume` | 0 to 100 |
| `/source` | A source's name. `None` if what plays can't be chosen |
| `/shuffle` | `ON` or `OFF` |
| `/repeat` | `off`, `all` or `one` |
| `/receivers/<id>` | `ON` or `OFF`. The ids are those of [`GET /receivers`](../api/reference.md#receivers) |
| `/sync_error_ms` | A number. `None` while nothing plays |
| `/underruns` | A number |

All of these are retained, so whoever connects later gets them at once. Audio Ninja listens on these:

| Topic | Payload |
|---|---|
| `/transport/set` | `play`, `pause`, `stop` |
| `/volume/set` | 0 to 100 |
| `/source/set` | A source's name, from `source_list` |
| `/shuffle/set` | `ON`, `OFF` |
| `/repeat/set` | `off`, `all`, `one` |
| `/receivers/<id>/set` | `ON`, `OFF` |

For example, with Mosquitto's own tools:

```bash
mosquitto_sub -h homeassistant.local -u audio-ninja -P 'your password' -v -t 'audio-ninja/#'
mosquitto_pub -h homeassistant.local -u audio-ninja -P 'your password' -t audio-ninja/volume/set -m 40
```

Commands with the retain flag are ignored, because the broker would repeat them at every connection.

The device is described in one message on `homeassistant/device/audio_ninja_<id>/config`. The daemon sends it when it
connects, and whenever Home Assistant says on `homeassistant/status` that it has started.

## Settings

`audio-ninja mqtt connect` writes them to [the setup file](../reference/configuration.md#the-setup-file), and the
[API](../api/reference.md#home-assistant-mqtt) can change them too:

```toml
[mqtt]
broker = "homeassistant.local"         # port 1883, or "host:port". Left out: off
username = "audio-ninja"
base_topic = "audio-ninja"             # default
discovery_prefix = "homeassistant"     # default
identity = "4f0c…"                     # made by the daemon; Home Assistant knows it by this
```

Two daemons on one broker need different base topics, or each does what is meant for the other:

```bash
audio-ninja mqtt connect homeassistant.local --username audio-ninja --base-topic audio-ninja-den
```
