---
title: HTTP API
---

Everything the app does goes through the daemon's HTTP API, so your own scripts and programs can do the same. It speaks
JSON, below `http://127.0.0.1:8080/api/v1`.

- **[API reference](reference.md)**: every address, what to send and what comes back.
- **[Live events](events.md)**: a WebSocket that tells you when something changes, so you don't have to ask again and
  again.
- **[OpenAPI file](../../../../../crates/daemon/openapi.yaml)**: for tools that make a client in your language.

## Try it

With the [daemon running](../get-started/quick-start.md) on the same computer:

```bash
curl http://127.0.0.1:8080/api/v1/status
```

```json
{"status":"running","version":"0.1.0","uptime_secs":2}
```

Choose a layout, load a file and play it. The file is on the daemon's computer:

```bash
curl -X POST http://127.0.0.1:8080/api/v1/layout \
  -H 'Content-Type: application/json' -d '{"preset": "5.1"}'
curl -X POST http://127.0.0.1:8080/api/v1/transport/load-file \
  -H 'Content-Type: application/json' -d '{"file_path": "/home/you/Music/song.flac"}'
curl -X POST http://127.0.0.1:8080/api/v1/transport/play
```

See what plays, and stop it:

```bash
curl http://127.0.0.1:8080/api/v1/now-playing
curl -X POST http://127.0.0.1:8080/api/v1/transport/stop
```

## From another computer

The daemon answers only its own computer until you turn on
[remote access](../reference/configuration.md#remote-access-and-the-api-token). Requests from other devices then need
the API token, which `audio-ninja token show` prints on the daemon's computer:

```bash
curl -H "Authorization: Bearer $AUDIO_NINJA_TOKEN" http://192.168.1.20:8080/api/v1/status
```

The connection isn't encrypted. Two addresses take their token differently:

- [`/events`](events.md#from-another-computer) also takes it in the address, because browsers can't send the header
  there.
- `/stream/…`, the [HTTP audio streams](reference.md#streams--stereo-zones), has a token of its own for each stream,
  because speakers can't send the header.

## From a web page

A page may call the API if the daemon served it, which is how the app works in a browser, or if you name its address
when you start the daemon:

```bash
audio-ninja-daemon --allow-origin http://localhost:5173
```

Any other page gets `403`, with or without the token, so that a web site you visit can't control your speakers. Programs
that aren't web pages, such as `curl`, aren't asked. Which names of the daemon's own page count is under
[Behind a reverse proxy](../reference/configuration.md#behind-a-reverse-proxy).

## Answers

The body is the answer itself, without a wrapper around it. Some commands answer with no body.

| Status | Meaning |
|---|---|
| `200`, `201`, `202`, `204` | Done, made, started, or done with nothing to say |
| `400` | The request can't be done as it is |
| `401` | The token is missing or wrong |
| `403` | The request came from a web page that isn't allowed |
| `404` | There is no such thing, or no such address |
| `405` | The address is right, and the method isn't |
| `409` | Not now: nothing is loaded, or a calibration runs, for example |
| `415` | The `Content-Type: application/json` header is missing |
| `422` | The JSON doesn't have the fields this address needs |

Most errors say why in `{"error": "…"}`. A few have no body, and those about the request's form (`415`, `422`) are plain
text. The [reference](reference.md) has what each address can answer.

Version 0.1 makes no promise yet that the API stays the same. Changes are in the
[changelog](../../../../../CHANGELOG.md).
