# Report: H6 Reference section

- **Plan**: [H6-reference.plan.md](../plans/completed/H6-reference.plan.md)
- **Branch**: `feat/H6-docs-reference`
- **Status**: built

## What changed for a reader

| Page | Was wrong | Now |
|---|---|---|
| Command line | Nothing on `calibration`, `receivers`, `dlna`, `cast`, `sendspin`, `mqtt`, `input` and `output`; half the page was about the terminal screens | Every command, option and default, made from the program |
| Terminal screens | "5 screens", keys to play, stop, calibrate and refresh, "Professional UI", 60 frames a second | Seven screens, the four keys that work, and which lists aren't real |
| Settings | `--http-stream`, `--no-dlna-search` and `--no-cast-search` missing; 9 of the 27 presets; an example cut short, which the daemon couldn't load | Every option, made from the program; a table of what the file holds; an example that a test loads |
| API reference | 7 endpoints missing; a list of audio options in the middle; error codes missing | All 113, with fields, limits and answers from `openapi.yaml` |
| HTTP API | Which web pages may call it was on another page; `405`, `409`, `415` missing | Both there |
| Live events | "TUI", example with nothing to run it with | An example to paste |

The READMEs of the daemon and the command line repeated the lists by hand, and named a variable (`AUDIO_NINJA_DAEMON`)
that nothing reads. They link to the pages now.

## Problems found in the code, not changed here

1. **Terminal screens**: the keys that the screens name (`P`, `S`, `R`, `C`, `A`, and `r` in the bottom line) do nothing,
   and `p` goes to the previous screen (`crates/cli/src/tui/handler.rs`).
2. **Terminal screens**: Input and Output show made-up devices ("Built-in Speaker", "HDMI Audio"), because the lists are
   never asked for (`tui/ui.rs`, `main.rs`).
3. **`GET /stats/network` isn't measured**: it multiplies the sample rate while something plays, and the packet counts
   are fixed at 0 (`crates/daemon/src/api.rs`, `stats_network`).
4. **`/speakers` is always empty**: nothing calls `add_speaker`. So are `/stats/sync`, the counts in `/stats`,
   `audio-ninja speaker …` and the Speakers screen.
5. **`GET /input/devices` gives an `id` that no other call takes** (`USB Audio (usb-audio)`; the others want
   `input_0`), and cuts a name at its first bracket, so the app can't choose such an input. It and
   `GET /output/devices` say 2 channels for every device, and the first output is always the default.
6. **`POST /output/select` answers `404`** until somebody has asked for `GET /output/devices`.
7. **`POST /transport/mode`** changes a word in the status and nothing else.
8. `last_error` in the playback status also keeps refused requests, such as a zone that isn't one, and the Transport
   screen shows it.
9. `GET /stats/daemon` gives 0 for processor and memory outside Linux.

## Mistakes in `openapi.yaml`, for H2

- `409` of `/calibration/start`, `cancel`, `apply` and `export` has a body, `{"error": …}`, that isn't described.
- `404` is missing for `/dlna/{udn}/volume` and `/cast/{id}/volume`, and `400` for a `/speakers/{id}` that isn't a UUID.
- `POST /zones` lists `warnings` among what to send. It is in the answer only.
- `Event.type` lacks `now_playing`. `POST /output/select` lacks `engine_output` in its answer.
- `/input/select` doesn't say what `source_id` may be, and `device` of `load-input` points to an `id` that isn't there.

## Decisions

- **Two small tests under `crates/`** start the long CI jobs once. They are why the pages can't fall behind again.
- **The site's CI job also runs when `openapi.yaml` changes**, as the reference comes from it.
- **`crates/daemon/README.md` and `crates/cli/README.md`** are outside the site, and were cut down here, because the pages
  they repeated are complete now.
- `js-yaml` (MIT), already installed by Astro, is now named. It only runs when the site is built.

## Not checked

- Answers that need a device: real inputs and outputs, DLNA, Cast, Sendspin players, a finished calibration. Their
  examples match `openapi.yaml`, and the code.
- **Doc examples aren't run in CI**, apart from the example of the setup file. They were run by hand.
