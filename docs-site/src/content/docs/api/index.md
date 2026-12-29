---
title: HTTP API
---

Everything the app does goes through the daemon's HTTP API, so your own scripts and programs can do the same. It
speaks JSON, below `http://127.0.0.1:8080/api/v1`.

- **[API reference](reference.md)**: every endpoint, with its request and response.
- **[Live events](events.md)**: a WebSocket that tells you when something changes, so you don't have to ask again and
  again.
- **[OpenAPI file](../../../../../crates/daemon/openapi.yaml)**: for tools that generate a client in your language.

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

The connection is not encrypted. Web pages from other addresses are refused, with or without the token.

## Answers

| Status | Meaning |
|---|---|
| `200` | Done. The body is the answer itself, without a wrapper around it. Some commands answer with no body |
| `400` | The request can't be done as it is. `{"error": "…"}` says why |
| `401` | The token is missing or wrong |
| `403` | The request came from a web page that isn't allowed |
| `404` | There is no such thing, or no such address |
| `422` | The JSON doesn't have the fields this endpoint needs. The body is plain text |

Other errors have their own codes in the [reference](reference.md).

Version 0.1 makes no promise yet that the API stays the same. Changes are in the
[changelog](../../../../../CHANGELOG.md).
