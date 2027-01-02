---
title: Live events
---

The daemon tells you when something changes, over a WebSocket, so that you don't have to ask again and again. The app
uses it, and your own programs can too.

```text
ws://127.0.0.1:8080/api/v1/events
```

Try it with Node 22, or without the first line in the console of a browser page that
[may call the API](index.md#from-a-web-page). Start something playing, and it prints a line four times a second:

```bash
node -e "
const ws = new WebSocket('ws://127.0.0.1:8080/api/v1/events?topics=transport,position');
ws.onmessage = (message) => {
  const event = JSON.parse(message.data);
  if (event.type === 'position') console.log('at frame', event.data.position);
};"
```

## What a message looks like

Every message is JSON, with the same four fields:

```json
{ "type": "transport", "seq": 42, "ts_ms": 1767225600123, "data": { "transport_state": "Playing", "...": "..." } }
```

- `type` is the topic, or one of the [other messages](#other-messages).
- `seq` counts up over the whole daemon, so you can tell whether you have seen an event of a topic. The other messages
  carry the latest number when they were sent. What comes after them can have a lower one, so don't skip events by
  theirs.
- `ts_ms` is when the daemon sent it, in milliseconds since 1970 (UTC).
- `data` depends on the type.

## Topics

Without choosing, you get every topic except `meters`.

| Topic | Sent when | `data` |
|-------|-----------|--------|
| `transport` | Play state, file, live input, network stream (its state, station, title, reconnects or error), loaded media, mode or last error changes | Same as [`GET /transport/playback-status`](reference.md#transport-control) |
| `position` | The position moves (at most 4 times a second while playing), playback stops or pauses, or the loaded media changes | `position`, `total_samples`, `sample_rate`, `transport_state`, `timeline_error_ms`, `underruns` |
| `meters` | Continuously, at your `meter_hz` (1 to 20, default 10) | Same as [`GET /stats/audio-levels`](reference.md#statistics) |
| `sinks` | A sink opens or closes, its channel count or master role changes, the default sink changes, a network speaker asks for something else or leaves, or the charge of a [battery](../speakers/battery.md) changes | `default_sink`, `active` (each with `id`, `channels` and `master`), `listeners` (each with `id`, `name`, `mode`, `facing` and `problem`), `batteries` (by sink id, each with `percent`, `charging` and `updated_at`) |
| `speakers` | The layout, the active saved layout, the routes, the test tone or the list of discovered speakers changes (it is always empty) | `layout_speakers` (their ids), `active_layout` (a [saved layout](reference.md#saved-layouts)'s id or `null`), `routing_mode`, `routes`, `test_tone`, `discovered` |
| `seats` | The seat, the saved seats or what the seat changes on the speakers changes | Same as [`GET /seats`](reference.md#seats) |
| `calibration` | The phase, the speaker being measured, the results, the progress (in 1 % steps) or the microphone's level (in 1 dB steps) change | Same as [`GET /calibration/status`](reference.md#calibration) |
| `placement` | The same of a measurement from another place, or what is known about where speakers stand | Same as [`GET /placement`](reference.md#placement) |
| `config` | Processing or bass settings, the ears for headphones, what plays the bass, or the stored setup change | `processing` (as `GET /processing`), `ears` (as [`GET /processing/ears`](reference.md#get-processingears)), `bass` (`settings`, `plays_on` and `crossed_over`, see [Bass management](reference.md#bass-management)), `stored` (as `GET /config`, or `null` with `--no-config`) |
| `queue` | An item is added, removed or moved, the current item changes, or shuffle or repeat | Same as [`GET /queue`](reference.md#play-queue) |
| `playlists` | A playlist is made, changed or deleted | Same as [`GET /playlists`](reference.md#playlists): their names, without what is in them |
| `receivers` | A receiver is turned on or off or fails, a sender starts or stops, or the policy changes | Same as [`GET /receivers`](reference.md#receivers) |
| `now_playing` | The title, artist, album or cover of what is loaded changes | Same as [`GET /now-playing`](reference.md#now-playing) |
| `updates` | A check for a newer version ends, or the daily check is turned on or off | Same as [`GET /updates`](reference.md#updates) |

`sinks` says which sinks are open, without their counters. For those, ask
[`GET /sinks/active`](reference.md#get-sinksactive).

When you choose a topic, the daemon first sends its latest event, so you know where things stand without asking. Around
a change of topics the same `seq` can come twice: ignore the second.

## Choose topics

In the address:

```text
ws://127.0.0.1:8080/api/v1/events?topics=transport,position,meters&meter_hz=5
```

An unknown topic, or a `meter_hz` outside 1 to 20, is refused with `400` before the WebSocket opens.

Or send a message at any time. It replaces all you had chosen:

```json
{ "type": "subscribe", "topics": ["transport", "meters"], "meter_hz": 20 }
```

The daemon answers with `subscribed`, and then with the latest event of each topic that is new.

## Other messages

| `type` | Meaning |
|---|---|
| `hello` | The first message. `data` has the daemon's `version`, all its `topics`, those you are `subscribed` to, and `meter_hz` |
| `subscribed` | The answer to your subscribe message, with `topics` and `meter_hz` |
| `heartbeat` | Every 15 seconds, with nothing in `data`. If nothing at all comes for 45 seconds, the connection is dead: open a new one |
| `lagged` | You were too slow, and `data.missed` events were dropped. The latest event of each of your topics follows |
| `error` | Your message couldn't be read, or named an unknown topic. `data.message` says why. Nothing else changes |

## From another computer

The daemon asks for its [API token](../reference/configuration.md#remote-access-and-the-api-token) as everywhere else.
Send it when you open the WebSocket, in one of three ways:

- **`Authorization: Bearer <token>`**, from programs that can set headers.
- **As a protocol**, from a browser: `new WebSocket(url, ['bearer.' + token])`. The app does this.
- **`?access_token=<token>`** in the address. It works, but the token can end up in logs.

## Limits

- 64 connections at once. One more gets `503`.
- 4 KB for a message you send. A larger one closes the connection.
- The daemon looks for changes every 50 ms, and at once when you play, pause, stop or seek. A test makes sure that
  `transport` comes within 100 ms of `POST /transport/play`. That was measured on one computer, with an output that
  makes no sound.
