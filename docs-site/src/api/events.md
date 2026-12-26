# Live Events (WebSocket)

The daemon pushes changes to clients over one WebSocket, so they don't have to
poll. The GUI and the TUI use it; anything else can too, such as a dashboard or
a home-automation bridge.

```
ws://127.0.0.1:8080/api/v1/events
```

Every message is JSON with a `type` and a `seq`. `seq` counts up across the
whole daemon, so a client can tell whether it has seen an event of a topic.
Control messages (`hello`, `subscribed`, `heartbeat`, `lagged`, `error`) carry
the latest `seq` at the time they were sent; the current state sent after them
can have lower numbers, so don't use a control message's `seq` to skip topic
events.

```json
{ "type": "transport", "seq": 42, "ts_ms": 1767225600123, "data": { "transport_state": "Playing", "...": "..." } }
```

`ts_ms` is when the daemon sent the event, in milliseconds since 1970 (UTC).

## Topics

Pick topics in the address, or later with a subscribe message. Without either,
you get every topic except `meters`.

| Topic | Sent when | `data` |
|-------|-----------|--------|
| `transport` | Play state, file, live input, network stream (its state, station, title, reconnects or error), loaded media, mode or last error changes | Same as [`GET /transport/playback-status`](reference.md#transport-control) |
| `position` | The position moves (at most 4 times a second while playing), playback stops or pauses, or the loaded media changes | `position`, `total_samples`, `sample_rate`, `transport_state`, `timeline_error_ms`, `underruns` |
| `meters` | Continuously, at your `meter_hz` (1 to 20, default 10) | Same as [`GET /stats/audio-levels`](reference.md#statistics) |
| `sinks` | A sink opens or closes, its channel count or master role changes, the default sink changes, or a network speaker asks for something else or leaves | `default_sink`, `active` (each `id`, `channels`, `master`), `listeners` (each `id`, `name`, `mode`, `facing`, `problem`) |
| `speakers` | The layout, the active saved layout, the routes, the test tone or the discovered speakers change | `layout_speakers`, `active_layout` (a [saved layout](reference.md#saved-layouts)'s id or `null`), `routing_mode`, `routes`, `test_tone`, `discovered` |
| `calibration` | The phase, the speaker being measured, the results, or the progress (in 1 % steps) change | Same as [`GET /calibration/status`](reference.md#calibration) |
| `config` | Processing or bass settings, what plays the bass, or the stored setup change | `processing` (as `GET /processing`), `bass` (`settings`, `plays_on` and `crossed_over`, see [Bass management](reference.md#bass-management)), `stored` (as `GET /config`, or `null` with `--no-config`) |
| `queue` | An item is added, removed or moved, or the current item changes | Same as [`GET /queue`](reference.md#play-queue) |
| `receivers` | A receiver is turned on or off or fails, a sender starts or stops, or the policy changes | Same as [`GET /receivers`](reference.md#receivers) |

`sinks` reports which sinks are open, not their counters; read
`GET /sinks` or `GET /stats/latency` for underruns and timing.

When you subscribe to a topic, the daemon first sends its latest event (the
current state), then live events. So a client never needs a separate read to
start. Around a change of subscription the same `seq` can arrive twice; ignore
one you already have.

## Choosing topics

In the address:

```
ws://127.0.0.1:8080/api/v1/events?topics=transport,position,meters&meter_hz=5
```

An unknown topic or a `meter_hz` outside 1 to 20 is refused with
`400 Bad Request` before the WebSocket opens.

Or send a message at any time. It replaces the whole set:

```json
{ "type": "subscribe", "topics": ["transport", "meters"], "meter_hz": 20 }
```

The daemon answers with `subscribed`, then sends the current state of any topic
you added.

## Messages from the daemon

Besides the topics above:

| `type` | Meaning |
|--------|---------|
| `hello` | First message. `data`: `version`, `topics` (all of them), `subscribed`, `meter_hz`. |
| `subscribed` | Reply to a subscribe message. `data`: `topics`, `meter_hz`. |
| `heartbeat` | Every 15 seconds, with empty `data`. If nothing at all arrives for 45 seconds, treat the connection as dead and reconnect. |
| `lagged` | You fell behind and `data.missed` events were dropped. The daemon then resends the current state of your topics; reread anything else you keep. |
| `error` | A message could not be read or asked for an unknown topic. `data.message` says why. Your subscription is unchanged and the stream stays open. |

## Limits

- At most 64 clients at once; more get `503 Service Unavailable`.
- Messages from a client may be at most 4 KB; a larger one closes the
  connection.

## Timing

The daemon looks at the engine every 50 ms while at least one client is
connected, and at once after a transport request (play, pause, stop, seek). A
`transport` event normally arrives within a few milliseconds of
`POST /transport/play` returning; the tests require it within 100 ms. With no
client connected, the daemon does no work for events.

Measured in tests on the null output and loopback only.

## Access

The stream follows the same rules as the rest of the API. A browser page from
an origin the daemon doesn't know gets `403 Forbidden` when it tries to open the
WebSocket (see [CORS](reference.md#cors)).

When the daemon asks for its API token (requests from other devices, or from
this computer with `--require-token-for-loopback`), send it with the upgrade
request in one of three ways:

- `Authorization: Bearer <token>`, from clients that can set headers (the TUI does)
- a `bearer.<token>` entry in `Sec-WebSocket-Protocol`, which browsers can send:
  `new WebSocket(url, ['bearer.' + token])`. The daemon picks that entry as the
  connection's protocol (the GUI does this)
- `?access_token=<token>` in the URL. This works too, but the token can end up in
  logs, so prefer the other two

## Example (browser or Node 22)

```javascript
const ws = new WebSocket('ws://127.0.0.1:8080/api/v1/events?topics=transport,position');
ws.onmessage = (msg) => {
  const ev = JSON.parse(msg.data);
  if (ev.type === 'transport') console.log('now', ev.data.transport_state);
  if (ev.type === 'position') console.log('at frame', ev.data.position);
};
```

## Clients

- **GUI**: while the stream is open, it stops polling transport, meters,
  calibration and the connection, and subscribes to meters only while
  something plays. The engine stats on Monitor still refresh every 3 seconds
  while Monitor is shown. If the stream closes, the GUI polls again and keeps
  trying to reconnect.
- **New app UI** (`crates/gui/ui/`, being built): follows the stream only and never polls. It
  reads the layout, the sinks and the zones again when an event says they may have changed,
  takes meters only while a screen shows them, and reconnects after 1 to 30 seconds.
- **TUI**: shows `live` in the footer while the stream is open and `polling`
  while it isn't; then it reads transport and calibration every 2 seconds.
