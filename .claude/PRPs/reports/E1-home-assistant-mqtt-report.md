# Report: E1 Home Assistant via MQTT

- **Plan**: [E1-home-assistant-mqtt.plan.md](../plans/completed/E1-home-assistant-mqtt.plan.md)
- **Branch**: `feat/E1-home-assistant-mqtt`
- **Status**: built; tested with a mock broker in CI, and by hand with Home Assistant 2026.12.3 and Mosquitto
  2.0.18 on one computer with a null output

## What was built

- **Daemon `mqtt/`**: the MQTT client, Home Assistant discovery, states and commands.
- **API, CLI, setup file**: `GET|POST /api/v1/mqtt`; `audio-ninja mqtt status|connect|off`; optional `[mqtt]`.
- **`EventHub::subscribe`**: the event bus for tasks inside the daemon.
- **Docs**: `guide/home-assistant.md`, configuration, API reference, OpenAPI, `SECURITY.md`, CLI README, CHANGELOG.

## Against the card

- Optional client with broker, credentials and base topic: done. Also Home Assistant's discovery prefix.
- "`media_player`-like set (state, volume, source select, play/pause/stop)": done as separate entities, because
  MQTT discovery has no media player. The guide's Universal media player makes one out of them.
- From I2, which landed first: title, artist and cover, as two sensors and an image. The Universal media player
  takes the cover but not the title or artist (it reads those only from a child player), as the guide says.
- Sensors (sync error, underruns) and receiver switches: done.
- Driven by the A4 event bus: done.
- Tests against a mock broker, and the guide: done.

## Decisions and deviations

- **The password** is not in the setup file but in `mqtt-password` (0600 on Unix). It is dropped when the broker or
  user name changes, or someone with only API access could have it sent to a broker of their own.
- **Retained commands are ignored**: the broker would repeat them at every connection.
- **Discovery is not retained**, states are. Turning it off clears both.
- **Source** offers the play queue and the live inputs. What else can play has no "start" of its own; its name
  is in an attribute, and the select reads unknown.
- **Volume** uses the 0 to 100 curve of the Sendspin and Snapcast receivers.
- **Play** with nothing loaded starts the queue, for the time after a restart.
- **No version bump** of the setup file: an optional section, as D3 and D6 did. Old-format test:
  `test_mqtt_is_off_in_older_files_and_round_trips`.
- **Not in the app yet**: the broker is set with the CLI or the API.
- **No TLS**: said in the guide and `SECURITY.md`.

## Tried with Home Assistant

The device and all entities appeared; play, pause, stop, volume, source and a receiver switch worked, from the
entities and through the guide's Universal media player. Stopping the daemon made them unavailable, starting it and
restarting Home Assistant brought them back, and `mqtt off` removed the device. This found what the mock
broker could not: Home Assistant refuses the whole discovery message when the origin's URL is empty.

## Dependencies and licences

- `rumqttc` 0.25 without its TLS features: Apache-2.0. New with it: `flume` (Apache-2.0 or MIT), `spin` and
  `tokio-stream` (MIT).

## Needs a human

- A Home Assistant on its own machine, with the Mosquitto broker app and a Home Assistant user as the login.
- Real speakers, and a live input chosen from Home Assistant.
