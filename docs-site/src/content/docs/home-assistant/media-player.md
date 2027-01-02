---
title: One media player in Home Assistant
---

Home Assistant shows Audio Ninja as separate entities, because its MQTT discovery has
[no media player](https://www.home-assistant.io/integrations/mqtt/#mqtt-discovery). Home Assistant's own
[Universal media player](https://www.home-assistant.io/integrations/universal/) can combine them into one card with
play, pause, stop, volume, source and cover.

:::caution[Status: tested in simulation only]
Tested with Home Assistant 2026.12.3 and simulated sound, except for shuffle and repeat, which are newer and haven't been
tried in Home Assistant itself.
:::

## What you need

- Audio Ninja [connected to Home Assistant](../home-assistant.md)
- Access to Home Assistant's `configuration.yaml`

## Add it

1. Add this to `configuration.yaml`. If you renamed the entities in Home Assistant, use your names:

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
         shuffle_set:
           action: "switch.turn_{{ 'on' if shuffle else 'off' }}"
           target:
             entity_id: switch.audio_ninja_shuffle
         repeat_set:
           action: select.select_option
           target:
             entity_id: select.audio_ninja_repeat
           data:
             option: "{{ repeat }}"
       attributes:
         volume_level: sensor.audio_ninja_playback|volume_level
         source: sensor.audio_ninja_playback|source
         source_list: sensor.audio_ninja_playback|source_list
         shuffle: sensor.audio_ninja_playback|shuffle
         repeat: sensor.audio_ninja_playback|repeat
         entity_picture: image.audio_ninja_cover|entity_picture
   ```

   Shuffle and repeat need Audio Ninja
   [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about). Leave out
   their lines with an older one.

2. Restart Home Assistant.
3. Add a media control card for **Audio Ninja** to your dashboard.

## Check it worked

The card's play button starts what is loaded, or the [play queue](../listen/queue.md) if
nothing is. Its volume follows the slider in the app.

## If something is wrong

- **The card doesn't show the track's name** → the Universal media player can't take it from sensors → put **Title** and
  **Artist** beside it on the dashboard.
- **There is no picture** → what plays has no cover, or one over 1 MB → nothing to do.
- **The card is unavailable** → an entity in the text above has another name → compare them with those under
  **Settings → Devices & services → MQTT → Audio Ninja**.
