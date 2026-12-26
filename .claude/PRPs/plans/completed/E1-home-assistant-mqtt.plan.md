# Plan: E1 Home Assistant via MQTT

- **Card**: [E1](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/E1-home-assistant-mqtt`

## Goal

Home Assistant shows Audio Ninja and controls it, through the MQTT broker it already uses.

## What Home Assistant supports

Its MQTT documentation (read 2026-12-26) lists the platforms of MQTT discovery. **`media_player` is not
one of them.** So the player is a set of entities (sensor, buttons, number, select, switches), and the guide
shows how the Universal media player combines them. The same page prefers discovery that is sent on Home
Assistant's birth message over retained discovery, and one device message over one per entity.

## Design

- `crates/daemon/src/mqtt/`
  - `entities.rs`: topics, discovery message, states and command parsing. Pure, unit tested.
  - `session.rs`: the connection (rumqttc), reconnecting, what changed, carrying out commands with the
    API's own handlers.
  - `mod.rs`: settings, the password, `GET|POST /api/v1/mqtt`.
- Driven by the A4 event bus: `EventHub::subscribe` gives a task in the daemon what a WebSocket client gets.
  An event says that something changed; the state is read from the engine's snapshot. Subscribed only while
  connected, so the sampler does not run for nothing.
- Setup file: optional `[mqtt]`, no version bump (as D3 and D6), with an old-format test. The password is in a
  file of its own (`mqtt-password`, owner-only), as the API token is, so nothing that shows the setup can show it.
- Titles and covers come from I2's `now_playing`: two sensors, attributes named as a media player's, and the
  picture itself on `/cover`, since Home Assistant can't fetch it from the API without the token.

## Tests

- Unit: commands and what is refused, states, discovery against its topics.
- `mqtt_tests.rs` against a mock broker on a real socket: discovery, states, commands, retained commands, the
  birth message, a lost connection, turning off, bad settings, and where the password must not be.
- By hand: Mosquitto and a real Home Assistant.
