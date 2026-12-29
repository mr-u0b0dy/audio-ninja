---
title: Home Assistant
---

Audio Ninja can show up in [Home Assistant](https://www.home-assistant.io) as a device, so your
dashboards and automations can play, pause and stop it, set the volume, choose the source and turn
[receivers](listen/receivers.md) on and off. The two talk through an MQTT broker, which most Home
Assistant installations with MQTT devices already have.

It is off until you set a broker.

:::tip[What has been tested]
Tested on one computer with Home Assistant 2026.12.3, the Mosquitto 2.0 broker and simulated sound.
Not tried yet: a Home Assistant on a machine of its own, and real speakers.
:::

## Connect it

1. **In Home Assistant**, set up MQTT if you haven't: install the **Mosquitto broker** app (it used to be
   called an add-on), then add the **MQTT** integration under **Settings → Devices & services**. Home
   Assistant's [MQTT page](https://www.home-assistant.io/integrations/mqtt/) has the details.
2. **Make a login for Audio Ninja.** With the Mosquitto broker app, any Home Assistant user works, so add
   one for it under **Settings → People → Users**.
3. **On the computer that runs the daemon**, connect. It asks for the password:

   ```bash
   audio-ninja mqtt connect homeassistant.local --username audio-ninja
   ```

4. **In Home Assistant**, open **Settings → Devices & services → MQTT**. "Audio Ninja" is in the list of
   devices.

`audio-ninja mqtt status` shows whether it is connected and, if not, why. The daemon connects again
by itself after a restart of either side. `audio-ninja mqtt off` disconnects and takes the device out
of Home Assistant. If the broker can't be reached at that moment, the device stays there as "unavailable"; delete
it in Home Assistant then.

The settings can't be changed in the app yet, only here, with the [API](api/reference.md#home-assistant-mqtt)
or in the setup file.

## What you see

| Entity | Kind | What it does |
|--------|------|--------------|
| Playback | Sensor | `playing`, `paused` or `stopped`. Its attributes hold the track, the volume, the source and the list of sources |
| Play, Pause, Stop | Buttons | As in the app. **Play** starts the [play queue](listen/streams-and-queue.md) when nothing is loaded |
| Volume | Number, 0 to 100 % | Audio Ninja's volume, for everything it plays. 100 % is full (0 dB), 0 % is silent |
| Source | Select | **Play queue**, and each live input of the daemon's computer. Choosing one plays it |
| … receiver | Switches | One for each receiver: DLNA, AirPlay 1, Snapcast and Sendspin |
| Title, Artist | Sensors | What plays, as the app shows it. The album is an attribute of **Playback** |
| Cover | Image | The cover of what plays; "unavailable" when there is none |
| Sync error | Sensor (diagnostic) | How far the main output is behind (+) or ahead (−) of the clock, in ms |
| Underruns | Sensor (diagnostic) | How often an output ran out of audio since the daemon started |

- **Source** reads "unknown" while something plays that can't be chosen there, such as a file you opened
  in the app or a phone playing through a receiver. The `source` attribute of **Playback** still says what
  it is.
- Covers over 1 MB are left out, because some brokers refuse messages that large.
- When the daemon stops or loses the network, everything reads "unavailable".
- The two diagnostic sensors change at most every 10 seconds, to keep Home Assistant's history small.
- Inputs that you plug in later are listed after Home Assistant or the daemon restarts.

## As one media player

Home Assistant's MQTT discovery has [no media player](https://www.home-assistant.io/integrations/mqtt/#mqtt-discovery),
which is why you get separate entities. To have one media player card, let Home Assistant's own
[Universal media player](https://www.home-assistant.io/integrations/universal/) combine them. Add this to
`configuration.yaml` and restart Home Assistant:

```yaml
media_player:
  - platform: universal
    name: Audio Ninja
    unique_id: audio_ninja_player
    device_class: speaker
    state_template: >-
      {{ {'stopped': 'idle'}.get(states('sensor.audio_ninja_playback'),
         states('sensor.audio_ninja_playback')) }}
    commands:
      media_play:
        action: button.press
        target:
          entity_id: button.audio_ninja_play
      media_pause:
        action: button.press
        target:
          entity_id: button.audio_ninja_pause
      media_stop:
        action: button.press
        target:
          entity_id: button.audio_ninja_stop
      volume_set:
        action: number.set_value
        target:
          entity_id: number.audio_ninja_volume
        data:
          value: "{{ (volume_level * 100) | round }}"
      select_source:
        action: select.select_option
        target:
          entity_id: select.audio_ninja_source
        data:
          option: "{{ source }}"
    attributes:
      volume_level: sensor.audio_ninja_playback|volume_level
      source: sensor.audio_ninja_playback|source
      source_list: sensor.audio_ninja_playback|source_list
      entity_picture: image.audio_ninja_cover|entity_picture
```

The Universal media player can't take the title and artist from sensors, so the card shows the cover but not the
track's name. Put **Title** and **Artist** beside it on the dashboard.
There is no picture while what plays has no cover.

If you renamed the entities in Home Assistant, use your names.

## Who can control it

**Anyone who can publish on the broker can do all of this too**: play, stop, change the volume, start a
live input and turn receivers on, without Audio Ninja's API token. Anyone who can read from it sees what
plays. While a receiver is on, any device on
your network can play to it. So:

- Give the broker a password, and give logins only to what you trust. Brokers can also limit what each
  login may write (`acl_file` in Mosquitto).
- **The connection is not encrypted.** Audio Ninja doesn't do MQTT over TLS yet, so the user name and password
  cross your network readable. Use it at home, not over the internet, and don't reuse a password.

The daemon keeps the password in `mqtt-password` next to the setup file, readable only by you. It is never
in the setup file, the log, the API's answers or its events. If you change the broker or the user name,
the daemon forgets the password, so that it is never sent to a broker you didn't give it for.

## Settings and topics

```toml
[mqtt]
broker = "homeassistant.local"         # port 1883, or "host:port". Left out: off
username = "audio-ninja"
base_topic = "audio-ninja"             # default
discovery_prefix = "homeassistant"     # default
identity = "4f0c…"                     # made by the daemon; Home Assistant knows it by this
```

Two daemons on one broker need different base topics (`audio-ninja mqtt connect … --base-topic
audio-ninja-den`), or each does what is meant for the other.

You can use the topics without Home Assistant. Those that say something are retained; commands with the
retain flag are ignored, because they would be done again at every connection.

| Topic, after the base topic | Payload |
|-------|---------|
| `/availability` | `online` or `offline` |
| `/state` | `playing`, `paused`, `stopped` |
| `/attributes` | JSON: `media_title`, `media_artist`, `media_album_name`, `volume_level` (0 to 1), `source`, `source_list` |
| `/title`, `/artist` | Text; `None` if there is none |
| `/cover` | The picture itself (JPEG, PNG or WebP); empty if there is none |
| `/cover/availability` | `online` if there is a cover, otherwise `offline` |
| `/volume`, `/volume/set` | 0 to 100 |
| `/source`, `/source/set` | A source's name; `None` if what plays can't be chosen |
| `/transport/set` | `play`, `pause`, `stop` |
| `/receivers/<id>`, `/receivers/<id>/set` | `ON`, `OFF`; the ids are those of [`GET /receivers`](api/reference.md#receivers) |
| `/sync_error_ms`, `/underruns` | A number; `None` while nothing plays |

The device is described in one message on `homeassistant/device/audio_ninja_<id>/config`, sent when the
daemon connects and whenever Home Assistant says on `homeassistant/status` that it has started.
