# Plan: Snapcast-server sink

## Summary
The daemon can act as a Snapcast server. Each connected snapclient (stock Linux client or an
ESP32 port) becomes a one-channel sink `snapcast:<client id>` that the router can assign a
speaker to. Audio goes out as mono 16-bit PCM wire chunks stamped with the engine's
presentation time, so the clients play in step with the local cpal sink.

## User Story
As a home-theatre enthusiast with Pi/ESP32 Snapcast speakers, I want each one to play one
channel of my layout, so that I can build surround from hardware I already own.

## Problem → Solution
Only local devices and null sinks exist → `--snapcast-port 1704` starts a Snapcast server;
clients that connect appear in `/sinks` and can be wired to speakers like any other output.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: 4 — Snapcast-server sink
- **Estimated Files**: 12

---

## UX Design

### Before
```
Speakers → Wiring: Output [ cpal:hdmi | null | null:8 ]
```
### After
```
$ audio-ninja-daemon --snapcast-port 1704
Speakers → Wiring: Output [ cpal:hdmi | snapcast:b8:27:eb:..:01 (kitchen-pi) | ... ]
SL → snapcast:…:01 ch 1      SR → snapcast:…:02 ch 1
```

### Interaction Changes
| Touchpoint | Before | After | Notes |
|---|---|---|---|
| Daemon flags | `--timesync-port` | + `--snapcast-port`, `--snapcast-bind`, `--no-mdns` | Opt-in |
| `GET /sinks` | local + null | + connected Snapcast clients, kind `snapcast` | |
| Routes | local/null sinks | + `snapcast:<id>`, channel 0 | Works before the client connects (restored setups) |
| GUI / CLI | — | shows the new kind with no code change (kind text is generic) | |

---

## Mandatory Reading
| Priority | File | Lines | Why |
|---|---|---|---|
| P0 | `crates/core/src/sink/mod.rs` | all | `SpeakerSink`, `SinkShared`, id dispatch (`probe_sink`, `open_sink_with_channels`, `list_sinks`) |
| P0 | `crates/core/src/sink/null.rs` | all | Pacing thread + `Drop` join pattern to mirror |
| P0 | `crates/daemon/src/audio_engine/mod.rs` | 55-70, 687-830 | `fill`, `emit` (pts from timeline), `start_output` lead |
| P0 | `crates/daemon/src/audio_engine/outputs.rs` | 75-150 | `target_fill`, `begin_run`, timeline error, `align` |
| P1 | `crates/daemon/src/main.rs` | 50-120 | Opt-in network service wiring (`--timesync-port`) |
| P1 | `crates/core/src/timesync.rs` | all | Async server taking `Arc<dyn Clock>` |
| P2 | `crates/core/tests/sink_tests.rs` | all | Sink test style |

## External Documentation
| Topic | Source | Key Takeaway |
|---|---|---|
| Snapcast binary protocol | `snapcast/doc/binary_protocol.md` (develop) | LE; 26-byte base header (type,id,refersTo u16; sent,received sec/usec i32; size u32); Hello(5) → ServerSettings(3) → CodecHeader(1) → WireChunk(2); Time(4) reply carries `latency = t_server_recv − t_client_sent` |
| PCM codec header | same | A RIFF WAVE header gives rate, bits, channels |
| Discovery | snapclient browses `_snapcast._tcp` over mDNS when no host is given | Advertise with `mdns-sd` (already a core dependency) |

KEY_INSIGHT: clients play a chunk at `timestamp + bufferMs` (server time) minus their own latency.
APPLIES_TO: chunk timestamps — `timestamp = pts − bufferMs`, where pts is on the engine clock and
the engine clock is the server clock for time sync.
GOTCHA: no flush message exists. Re-sending a CodecHeader makes a client restart its stream,
which drops buffered audio (used for pause/seek/flush).
GOTCHA: Snapcast is GPL — implement from the protocol document only, copy no code.

---

## Patterns to Mirror
- **Opt-in network service**: `main.rs` `if let Some(port) = args.timesync_port { bind; tokio::spawn(serve(socket, clock)) }`.
- **Sink backend**: `null.rs` — `RingSink { _backend: Box<dyn Send> }` with a `PacingThread` that sets `alive=false` and joins on drop. The Snapcast sink is its own `SpeakerSink` impl (no ring: audio is encoded on write and sent ahead of time).
- **Errors**: `SinkError::{NotFound, Open}`; daemon logs with `tracing::{info,warn}`.
- **Tests**: integration tests in `crates/core/tests/*_tests.rs` using the public API; `#[tokio::test]` for async.

---

## Files to Change
| File | Action | Justification |
|---|---|---|
| `crates/core/src/sink/snapcast.rs` | CREATE | Protocol codec, server, client registry, `SnapcastSink` |
| `crates/core/src/sink/mod.rs` | UPDATE | `SinkKind::Snapcast`, `lead_ns()` trait method, `snapcast:` dispatch in list/probe/open |
| `crates/core/Cargo.toml` | UPDATE | `serde_json` to normal deps (Hello/ServerSettings JSON) |
| `crates/core/tests/snapcast_tests.rs` | CREATE | Protocol client in the test speaks to the server |
| `crates/daemon/src/audio_engine/mod.rs` | UPDATE | Start lead covers the sinks' `lead_ns` |
| `crates/daemon/src/audio_engine/outputs.rs` | UPDATE | `target_fill` covers the sinks' `lead_ns` |
| `crates/daemon/src/main.rs` | UPDATE | `--snapcast-port/--snapcast-bind/--no-mdns`; install before `restore()`; mDNS advert |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md` | UPDATE | `kind` enum gains `snapcast` |
| `docs-site/src/guide/snapcast.md` + sidebar | CREATE/UPDATE | Setup guide, honest limits |

## NOT Building
- FLAC/Opus encoding (PCM only this phase; FLAC is the follow-up for Wi-Fi bandwidth).
- Stereo clients (one channel per client).
- Snapcast JSON-RPC control API, groups, streams, client volume control (volume fixed at 100; trims do level).
- Authentication (Snapcast `Auth` is ignored; the port is opt-in and LAN-only by intent).
- Persisting Snapcast flags in `daemon.toml`.
- Feeding an external snapserver (decided: act as the server).

---

## Step-by-Step Tasks

### Task 1: Protocol codec (`snapcast.rs`, `mod proto`)
- **IMPLEMENT**: `Base { kind, id, refers_to, sent_ns, received_ns, size }` with `encode/decode` (26 bytes LE); `ns ↔ (sec, usec)` using `div_euclid`; builders: `server_settings(buffer_ms)`, `codec_header_pcm(rate, bits=16, ch=1)` (44-byte RIFF), `wire_chunk(ts_ns, &[i16])`, `time_reply(refers_to, recv_ns, sent_ns, latency_ns)`; `Hello` serde struct (`ID`, `HostName`, `ClientName`, `Instance`, `Version`, `SnapStreamProtocolVersion`, all optional/defaulted).
- **GOTCHA**: reject typed payloads over 1 MiB (disconnect) so a bad peer can't make us allocate.
- **VALIDATE**: unit tests: base round-trip, negative ns, RIFF fields.

### Task 2: Server + registry
- **IMPLEMENT**: `SnapcastServer { clock, slots: Mutex<HashMap<String, Arc<Slot>>> }`; `serve(listener)` accepts (max 64 clients), per connection: TCP_NODELAY, Hello within 10 s, id = `ID` (+ `#<Instance>` when > 1), slot found or created, old connection replaced, sends ServerSettings + CodecHeader(rate of the open sink, else 48 kHz). A writer task owns the socket half and drains `mpsc::Sender<Out>`; `Out::Time` is stamped `sent` right before writing. Reader answers Time, ignores ClientInfo; on EOF/error clears the slot's sender.
- `install(server)` / `installed()` global (`OnceLock`) used by the id dispatch; tests use the instance API.
- **VALIDATE**: test client: Hello → ServerSettings + CodecHeader; Time reply latency ≈ recv − sent.

### Task 3: `SnapcastSink`
- **IMPLEMENT**: one channel; `write_timed(pts, samples)` converts to i16, sends a WireChunk stamped `pts − buffer_ms`, tracks `written` and `end_pts`; drops audio if no client (counts `device_errors` when the queue is full). A pacing thread (5 ms) derives `frames_played`, `heard_frame/heard_at_ns`, underruns from `end_pts − now`, handles `flush` (re-sends CodecHeader, discards schedule) and clears `align_frames` (pts is already exact). `lead_ns()` = 250 ms. Opening sets the slot's rate and re-sends the CodecHeader when it changed.
- **VALIDATE**: chunk timestamp = pts − bufferMs; payload samples match; queued frames fall as time passes; flush → new CodecHeader.

### Task 4: Sink id dispatch
- **IMPLEMENT**: `SinkKind::Snapcast`; `list_sinks` appends connected clients; `probe_sink("snapcast:<id>")` returns info for any id while the server is installed (name says "not connected" if absent), else `NotFound` naming `--snapcast-port`; `open_sink_with_channels` refuses `min_channels > 1`.
- **VALIDATE**: unit test for id parsing and refusal; existing sink tests unchanged.

### Task 5: Engine lead
- **IMPLEMENT**: `SpeakerSink::lead_ns() -> i64 { 0 }`; `start_output`: `lead = max(device, max_lead) + START_MARGIN`, clamped; `target_fill` ≥ `max_lead + BLOCK_FRAMES`.
- **VALIDATE**: daemon tests unchanged (all leads 0 → same numbers).

### Task 6: Daemon flags + mDNS
- **IMPLEMENT**: `--snapcast-port <PORT>`, `--snapcast-bind <ADDR>` (default `0.0.0.0`), `--no-mdns`. Install the server *before* `restore()` so restored Snapcast routes validate; spawn `serve`; advertise `_snapcast._tcp.local.` with `enable_addr_auto`. A failing mDNS logs a warning only.
- **VALIDATE**: daemon starts with and without the flag; `/sinks` shows a connected test client.

### Task 7: Docs
- Snapcast guide (start flag, client command, wiring, limits: PCM bandwidth ≈ 0.8 Mbit/s per client at 48 kHz, sync done by snapclient, measure with `measure-sync`), API kind enum.

---

## Testing Strategy
| Test | Input | Expected |
|---|---|---|
| base round-trip | Base with negative/odd ns | identical after decode |
| codec header | 44100 Hz | RIFF, 1 ch, 16 bit, byte rate 88200 |
| hello handshake | test client Hello | ServerSettings JSON bufferMs, CodecHeader PCM |
| time reply | Time sent=X | refersTo = id, latency ≈ recv − X |
| sink stream | write_timed(pts, ramp) | WireChunk ts = pts − bufferMs, i16 payload |
| reconnect | client drops, reconnects same ID | open sink resumes sending |
| flush | flush flag | CodecHeader re-sent |
| unknown id | probe without server | NotFound mentioning `--snapcast-port` |
| real snapclient | Alpine `snapcast-client` in podman, `--player file` | tone decoded at the right level |

## Validation Commands
```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude audio-ninja-gui --all-targets --all-features -- -D warnings
cargo clippy -p audio-ninja-daemon -p audio-ninja --no-default-features --all-targets -- -D warnings
cargo test --workspace --exclude audio-ninja-gui --all-features --lib --test '*' -- --skip e2e_ --test-threads=1
```

## Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Real snapclient expects details the doc omits | M | H | Test against stock snapclient in a container |
| 250 ms lead too short for some clients | M | M | Constant in one place; clients add their own latency setting |
| Time replies queued behind audio skew sync | L | M | Stamp `sent` at write time; NODELAY |
| Wi-Fi bandwidth with PCM | M | M | Document; FLAC next |
