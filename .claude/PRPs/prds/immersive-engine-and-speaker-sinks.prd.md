# Immersive Engine & Multi-Protocol Speaker Sinks

## Problem Statement

Home-theatre and DIY-audio enthusiasts want immersive (5.1 to 9.1.6 and IAMF) sound on speakers they already own, but open tools make them choose. Snapcast syncs speakers but only plays stereo. CamillaDSP and REW correct rooms but don't distribute audio. Commercial ecosystems (Sonos, Atmos AVRs, Dirac) are closed and tied to their hardware. Audio Ninja claims to fill this gap, but its daemon has no audio path today: pressing Play changes a state flag and nothing sounds. Until audio actually flows, the project can't be used, demoed or tested end to end, and outside users have nothing to adopt.

## Evidence

- **Play produces no audio.** `play()`, `pause()` and `stop()` only assign `transport_state`, and nothing decodes, renders or outputs (`crates/daemon/src/engine.rs:159-170`). Playback position never advances.
- **Meters are fake.** Levels are generated with timestamp jitter (`crates/daemon/src/api.rs:421-438`). Calibration never makes progress, and IR extraction is a placeholder (`engine.rs:176-198`, `crates/core/src/calibration.rs:123`).
- **Sync and transport are scaffolding.** `PtpClock` applies a single non-negative offset and speaks no protocol (`crates/core/src/sync.rs:29-80`). The RTP payload is bincode `f32` with no presentation timestamp (`crates/core/src/transport.rs:229-248`). mDNS discovery is a placeholder (`crates/core/src/network.rs:186`).
- **There is no speaker-side client** for the native protocol anywhere in the repo.
- **IAMF content is arriving.** Samsung's 2025 TVs support Eclipsa Audio (IAMF), and LG supports IAMF on all its 2026 TVs. Sourced from Google's Open Source Blog (Jan 2025) and TechRadar / FlatpanelsHD reports.
- **Open sync ecosystems already have hardware.** Snapcast has several ESP32 client ports and many Pi deployments. Sendspin (Open Home Foundation) has ESPHome and Rust clients but is in technical preview.
- **Consumer protocols can't carry discrete surround.** AirPlay 2 from Apple TV is stereo (Apple documentation, as quoted in community threads). Google Cast group sync is closed source. No evidence was found of third-party per-channel streaming to Sonos.
- **Demand from outside users is an assumption.** It needs validating through GitHub Discussions and posts in the DIY audio, Snapcast and Home Assistant communities once Phase 4 can be demoed.

## Proposed Solution

Build a real-time engine in the daemon that decodes a source, renders it to the configured speaker layout with the existing `ReferenceRenderer`, VBAP and HOA code, and sends **one discrete channel per speaker** through a pluggable **`SpeakerSink`** layer. Every sink shares one engine clock and applies per-speaker delay and trim. Implement sinks in order of reach and honesty:
1. a local multichannel device (cpal), for any PC, AVR or USB interface
2. a **Snapcast-server sink**, where each speaker is a Snapcast client playing one channel, so existing Pi and ESP32 hardware works without new firmware
3. a native Audio Ninja RTP sink with a reference client
4. Sendspin
5. AES67, as a stretch goal

Protocols that can't carry discrete channels (AirPlay 2, Google Cast, Sonos, Bluetooth) are offered later only as clearly labelled **stereo zones**, never as surround speakers.

This approach is preferred over "write our own speaker firmware first", which has no hardware reach, and over "wrap AirPlay or Cast", which can't do surround and depends on closed or reverse-engineered stacks.

## Key Hypothesis

We believe a renderer that sends discrete channels to existing open-protocol speakers (local cpal plus Snapcast, then Sendspin) will let enthusiasts build an immersive system from hardware they already own.
We'll know we're right when **at least one person outside the project gets 5.1 playing across 3 or more mixed speakers with sync error ≤ 5 ms, following only the docs**.

## What We're NOT Building

- **Discrete surround over AirPlay 2, Google Cast, Sonos or Bluetooth.** The protocols don't carry per-speaker channels (see Evidence). These may appear later as stereo zones only.
- **Dolby Atmos or TrueHD decoding.** Proprietary and licensed. IAMF is the open immersive path.
- **Certified Dante or AES67 interoperability.** AES67 is a best-effort stretch sink only.
- **A music library or streaming-service front end.** Music Assistant and MPD do that. Audio Ninja is the engine and renderer behind them.
- **Custom speaker hardware or firmware** beyond a reference client binary for Linux, macOS and Windows (e.g. on a Pi).
- **Bundling or copying GPL code (e.g. Snapcast's) into this Apache-2.0 project.** We implement the protocols from their specifications only.

## Success Metrics

| Metric | Target | How Measured |
|--------|--------|--------------|
| Inter-speaker sync error (Snapcast + cpal, wired LAN) | ≤ 5 ms p95 | Click track recorded by one mic or a 2-channel interface next to two speakers. Measure the onset offset with a script added in Phase 3 |
| Inter-speaker sync error (Wi-Fi) | ≤ 10 ms p95 | Same method over Wi-Fi |
| End-to-end latency, local cpal | ≤ 50 ms | Loopback cable from output to input; cross-correlate (roadmap target) |
| Audio dropouts (local cpal, 1 h playback) | 0 underruns | Engine underrun counter exposed in `/stats/daemon` |
| Real metering | 100% of level readings come from the audio path | Delete the simulation code; integration test asserts meters respond to a known −20 dBFS tone |
| External adoption | ≥ 1 outside user reports a working mixed-speaker setup | GitHub Discussion or issue with their layout and protocols |
| Time to first sound for a new user | ≤ 15 min from install to stereo playback | Docs walkthrough timed by someone outside the project |

## Open Questions

- [ ] Is ≤ 5 ms the right sync target, or must we reach the roadmap's ±1 ms? (This affects whether software timestamping is enough.)
- [ ] What codec goes on the wire for the native sink: PCM16, FLAC or Opus? Snapcast clients already support PCM, FLAC and Opus.
- [x] Should Audio Ninja *act as* a Snapcast server, or feed audio into an existing snapserver per channel? **Resolved (Phase 4): act as the server** — one clock, one process, per-client streams.
- [ ] How do we keep speakers on *different* protocols in sync? Each protocol has its own clock domain; is a common delay budget enough?
- [ ] Is Sendspin stable enough to target? It's at 1.0.0-rc1 and in technical preview.
- [ ] Does IAMF remain "first"? Decoding via libiamf is deferred, so v1 inputs are PCM files plus FLAC/MP3/AAC/Opus.
- [ ] Which pure-Rust decoder: symphonia, or FFmpeg bindings for exotic formats? (TBD, needs a spike.)
- [ ] Windows and macOS loopback capture for "play system audio" (cpal has no loopback; `crates/core/src/input.rs:283`).
- [ ] Solo developer capacity: hours per week are unstated, so timelines are TBD.

---

## Users & Context

**Primary User**
- **Who**: A home-theatre or DIY-audio enthusiast on Linux, macOS or Windows. They have a PC or Pi as the source, a mix of speakers (AVR or multichannel interface, powered speakers on Pis or ESP32s running Snapcast, maybe a Sonos or AirPlay box), and 5.1 or IAMF content.
- **Current behavior**: Plays stereo through Snapcast or a single AVR. Room correction is done separately with REW and CamillaDSP. They can't combine wireless speakers into a surround layout.
- **Trigger**: Wanting surround or immersive playback without buying a matched commercial ecosystem.
- **Success state**: One app plays 5.1 across their mixed speakers, in sync, with per-speaker delay and trim set, and they can see real levels.

**Job to Be Done**
When I sit down to watch or listen, I want my mismatched speakers to play as one calibrated surround system, so I get immersive sound without vendor lock-in.

**Non-Users**
- Pro broadcast and live-sound engineers who need certified Dante or AES67. They're served by commercial tools.
- People who want a music library or streaming UI. They should use Music Assistant or MPD, possibly with Audio Ninja behind them later.
- People who only own AirPlay, Cast or Sonos speakers and expect surround from them. The protocols can't deliver it, and we say so.

---

## Solution Detail

### Core Capabilities (MoSCoW)

| Priority | Capability | Rationale |
|----------|------------|-----------|
| Must | Real-time engine thread: decode → `ReferenceRenderer` → layout mapping (VBAP / channel map) → sinks, with a real playback position and seek | Nothing else works without audio flowing |
| Must | `SpeakerSink` abstraction (open, write block at presentation time, latency report, close), with layout entries mapping each speaker to a sink and a channel | The core of "all speaker hardware and protocols" |
| Must | Local cpal sink honouring the selected device, using a lock-free ring buffer | Baseline for every user; fixes the default-device-only and mutex-in-callback issues |
| Must | Engine clock + per-speaker delay and trim (uses `SpeakerDescriptor.latency`) | Sync and level alignment are the product |
| Must | Snapcast-server sink: each Snapcast client = one speaker channel, with client discovery | Immediate reach to existing Pi and ESP32 hardware |
| Must | Real meters (peak/RMS per output channel from the engine) and a processing-settings API (DRC, loudness, headroom, binaural) | Removes simulated data; the GUI and CLI need it |
| Must | Daemon state persistence (layout, sinks, trims, processing) in a config file | Users can't re-enter a setup on every restart |
| Should | Native Audio Ninja RTP sink: PCM16 or Opus payload, presentation timestamps, a real time-sync exchange, a reference `audio-ninja-speaker` client binary, mDNS discovery | First-party path with full control; replaces the bincode-f32 scaffolding |
| Should | Working calibration: play the sweep through a sink, record via cpal input, FFT deconvolution, auto delay/trim/PEQ, apply + export (CamillaDSP / BruteFIR exist) | Turns placeholder calibration into a real feature |
| Should | Sendspin sink | Open, royalty-free, growing ESPHome base |
| Could | AES67 sink (RTP + PTP, SAP/mDNS announce) | Prosumer reach; ESP32-P4 and PipeWire support exist |
| Could | Stereo-zone adapter for AirPlay 2 / DLNA, fed a downmix and labelled "stereo zone" | Lets people include those speakers honestly |
| Could | PipeWire virtual sink / system-audio source | Daily-use input path on Linux |
| Won't (v1) | IAMF decode via libiamf | Depends on a working engine; next PRD |
| Won't | Surround over AirPlay, Cast, Sonos or Bluetooth; Atmos decode; Dante | See What We're NOT Building |

### MVP Scope

Play a stereo or 5.1 WAV/FLAC file from the daemon to **one local multichannel device (cpal)** and **2 or more Snapcast clients, each playing one channel**, with real meters and per-speaker delay and trim applied. Sync must be ≤ 5 ms p95 on a wired LAN. Daemon state persists across restarts. GUI and CLI can load, play, set trims and see levels. This covers Phases 1–4 + 5.

### User Flow

1. Install and start the daemon, then open the GUI or CLI.
2. The Sources view lists local output devices and discovered Snapcast clients.
3. The Speakers view: pick 5.1, then assign each speaker position to a sink and channel (e.g. L/R/C/LFE → AVR channels, LS/RS → two Pi Snapcast clients).
4. Play the test signal per speaker and adjust trim and delay (or run calibration, Phase 7).
5. Load a file and press Play. Audio comes out of all speakers in sync, and the meter bridge shows real levels.
6. Restart the daemon: the setup is preserved.

---

## Technical Approach

**Feasibility**: MEDIUM. Rendering and DSP exist and have tests. The real-time engine, clocking, transport timestamps and every sink must be built. `PtpClock` and the RTP payload are scaffolding to replace, not extend.

**Architecture Notes**
- **A dedicated real-time engine thread**, outside the tokio runtime. The REST layer talks to it through a lock-free command queue plus a shared snapshot for status and meters (the engine currently sits behind `RwLock` in async handlers).
- **The engine renders fixed-size blocks** (e.g. 480 frames at 48 kHz) into an `AudioBlock` with N output channels. A `ChannelRouter` maps the layout's speaker IDs to `(sink_id, sink_channel)` and applies per-speaker trim and delay before handing blocks to sinks.
- **`SpeakerSink` trait** (new, in `core`): `id()`, `kind()`, `channels()`, `clock_domain()`, `latency()`, `start(start_at)`, `write(block, presentation_time)`, `stop()`. Its `capabilities()` report `discrete_channels: bool`, so stereo-zone sinks can't be assigned surround positions.
- **Clock**: the engine owns a monotonic media clock. Network sinks get presentation timestamps (media clock + configured latency budget). Snapcast already carries server-timed chunks, and the native client gets an NTP-style time exchange with drift tracking. Sinks in different clock domains are aligned with a common latency budget and per-speaker delay.
- **Decode**: a pure-Rust decoder behind the existing `Demuxer`/`Decoder` traits in `crates/core/src/ffmpeg.rs`, replacing the stubs. Symphonia is a candidate, pending a spike.
- **Persistence**: a TOML or JSON config file in the platform config dir, loaded at daemon start and written on change.
- **API**: new endpoints for sinks, routing and processing, plus status and meters (consider SSE or WebSocket for meters later). The GUI redesign plan (`.claude/PRPs/plans/gui-console-redesign.plan.md`) already has honest "not available yet" states that these endpoints switch on.
- **Licensing**: protocols are implemented from specs. No GPL code is copied (Snapcast is GPL; Audio Ninja is Apache-2.0).

**Technical Risks**

| Risk | Likelihood | Mitigation |
|------|------------|------------|
| Sync across different protocols and clock domains misses ≤ 5 ms | H | Measure from Phase 3 on with the click-track script. Use a common latency budget and per-speaker delay. Publish the measured numbers honestly |
| Wi-Fi jitter and loss break sync or cause dropouts | M | Jitter buffer (exists; add tests), FEC (exists), adaptive latency budget, wired-LAN-first guidance |
| Real-time thread underruns on low-end hardware | M | Lock-free rings, preallocated buffers, no allocation or locking in callbacks, an underrun counter metric |
| Snapcast protocol details (versioning, codec negotiation) differ from assumptions | M | Spike first against stock snapclient and one ESP32 port; pin the tested versions |
| Sendspin spec changes (technical preview) | M | Implement after the core is stable; isolate it behind the trait |
| Cross-platform cpal quirks (channel counts, exclusive mode, loopback) | M | Test matrix on Linux (ALSA/PipeWire), macOS (CoreAudio), Windows (WASAPI); loopback stays an open question |
| Solo-developer bandwidth for a large scope | H | Phase gates. The MVP stops at Phase 5; later phases are independent PRP plans |

---

## Implementation Phases

<!--
  STATUS: pending | in-progress | complete
  PARALLEL: phases that can run concurrently (e.g., "with 3" or "-")
  DEPENDS: phases that must complete first (e.g., "1, 2" or "-")
  PRP: link to generated plan file once created
-->

| # | Phase | Description | Status | Parallel | Depends | PRP Plan |
|---|-------|-------------|--------|----------|---------|----------|
| 1 | Real-time engine core | Decode → render → output thread, media clock, real position/seek, real meters, processing API | complete | - | - | [plan](../plans/completed/realtime-engine-core.plan.md) · [report](../reports/realtime-engine-core-report.md) |
| 2 | Sink layer + local cpal sink | `SpeakerSink` trait, `ChannelRouter`, per-speaker trim/delay, cpal sink on the selected device with a lock-free ring | complete | - | 1 | [plan](../plans/completed/sink-layer-and-router.plan.md) · [report](../reports/sink-layer-and-router-report.md) |
| 3 | Clock & sync foundation | Presentation timestamps, time-sync exchange, drift tracking, jitter/sync/latency tests, click-track sync measurement tool | complete | with 5 | 2 | [plan](../plans/completed/clock-sync-foundation.plan.md) · [report](../reports/clock-sync-foundation-report.md) |
| 4 | Snapcast-server sink | One Snapcast client per speaker channel, client discovery, codec negotiation, sync verification | complete | - | 3 | [plan](../plans/completed/snapcast-sink.plan.md) · [report](../reports/snapcast-sink-report.md); verified with stock snapclient 0.35; ESP32 and measured ≤ 5 ms sync still to do on hardware |
| 5 | Persistence + client wiring | Daemon config file; GUI/CLI support for sinks, routing, trims, processing, real meters | complete | with 3 | 2 | part 1: [plan](../plans/completed/persistence-and-cli.plan.md) · [report](../reports/persistence-and-cli-report.md); part 2 (GUI): [plan](../plans/completed/gui-console-redesign.plan.md) · [report](../reports/gui-console-redesign-report.md) |
| 6 | Native RTP sink + reference speaker client | PCM16/Opus payload, timestamps, mDNS discovery, `audio-ninja-speaker` binary | complete | with 7, 8 | 3 | [plan](../plans/completed/native-rtp-speakers.plan.md), [report](../reports/native-rtp-speakers-report.md); not yet measured on Pis, Opus deferred |
| 7 | Working calibration | Sweep via sink, record via cpal input, FFT deconvolution, auto delay/trim/PEQ, apply + export | complete | with 6, 8 | 2, 5 | part 1 (maths + route EQ) done: [plan](../plans/completed/room-calibration-core.plan.md) · [report](../reports/room-calibration-core-report.md); part 2 (measurement in the engine) done: [plan](../plans/completed/room-calibration-engine.plan.md) · [report](../reports/room-calibration-engine-report.md);  part 3 (GUI, CLI, export) done: [report](../reports/room-calibration-ui-report.md). Not yet run with a real microphone |
| 8 | Sendspin sink | Sendspin server role behind `SpeakerSink` | complete (from spec `5240573`; FLAC and PCM; not yet tried with real players; no pairing) | with 6, 7 | 3 | [plan](../plans/completed/sendspin-sink.plan.md), [report](../reports/sendspin-sink-report.md) |
| 9 | AES67 sink (stretch) | RTP + PTP, SAP/mDNS announce | complete (software PTP, SAP only, no mDNS/RTSP; not yet tried with real AES67 gear) | - | 6 | [plan](../plans/completed/aes67-sink.plan.md), [report](../reports/aes67-sink-report.md) |
| 10 | Stereo-zone adapter (stretch) | AirPlay 2 / DLNA fed a downmix, labelled as stereo zones | moved | - | - | superseded by C1–C3 in [v0.2-platform-roadmap.prd.md](v0.2-platform-roadmap.prd.md) (DLNA, Cast, Bluetooth; AirPlay 2 dropped) |

### Phase Details

**Phase 1: Real-time engine core**
- **Goal**: Audio actually flows through the daemon.
- **Scope**:
  - replace the `ffmpeg.rs` stubs with a real decoder (WAV/FLAC minimum, more if the spike allows)
  - an engine thread with a command queue (load / play / pause / stop / seek) and a media clock that advances position
  - run `ReferenceRenderer` per block, and output through a temporary direct cpal path
  - compute per-channel peak/RMS and serve them from `/stats/audio-levels`; delete the jitter simulation
  - `GET/POST /api/v1/processing` wired to the renderer setters
- **Success signal**: A WAV file plays audibly. Position advances and seek works. A −20 dBFS test tone reads −20 ± 0.5 dB on the meters. The simulation code is gone and tests pass.

**Phase 2: Sink layer + local cpal sink**
- **Goal**: A protocol-agnostic output layer.
- **Scope**:
  - the `SpeakerSink` trait and capabilities in `core`
  - a `ChannelRouter` mapping layout speakers to sink channels, with trim (dB) and delay (ms)
  - the cpal sink on the *selected* device, with a lock-free SPSC ring and an underrun counter
  - layout config gains `sink_id` and `channel` per speaker
  - sink list / assign endpoints
- **Success signal**: 5.1 renders to a 6-channel device with the correct channel mapping (a per-speaker test tone confirms it). Trim and delay are audibly applied. 0 underruns in 1 hour.

**Phase 3: Clock & sync foundation**
- **Goal**: The shared timing every network sink depends on.
- **Scope**:
  - presentation-timestamped blocks
  - a time-sync exchange (NTP-style offset + drift) replacing the `PtpClock` scaffold
  - a latency-budget model
  - unit tests for `jitter`, `sync` and `latency`
  - a click-track measurement script (`scripts/measure-sync`)
- **Success signal**: Simulated clients with injected offset and drift converge to within 1 ms in tests. The measurement tool reports offsets reproducibly.

**Phase 4: Snapcast-server sink**
- **Goal**: Existing Snapcast hardware becomes immersive speakers.
- **Scope**:
  - implement the Snapcast server protocol from its spec, serving each client a mono stream of its assigned channel (PCM, then FLAC)
  - discover connected clients and expose them as assignable speakers
  - per-client latency maps to per-speaker delay
- **Success signal**: Stock snapclient on Linux and one ESP32 port each play their assigned channel. Sync is ≤ 5 ms p95 on a wired LAN alongside the cpal sink (measured).

**Phase 5: Persistence + client wiring**
- **Goal**: The setup survives restarts and is usable from the GUI and CLI.
- **Scope**:
  - a config file (layout, sink assignments, trims and delays, processing)
  - GUI: Sources lists sinks, Speakers assigns them, Processing applies settings, the meter bridge shows real levels (builds on the GUI redesign plan)
  - CLI equivalents
- **Success signal**: The full MVP user flow works from the GUI and from the CLI. Restarting the daemon preserves all of it.

**Phase 6: Native RTP sink + reference speaker client**
- **Goal**: A first-party path with full control.
- **Scope**:
  - replace the bincode-f32 payload with PCM16/Opus plus timestamps
  - real mDNS announce and discovery
  - an `audio-ninja-speaker` client binary (Linux, macOS, Windows; Pi-friendly) using the Phase 3 sync
- **Success signal**: Two reference clients on Pis play in sync within ≤ 5 ms p95 (wired) and ≤ 10 ms (Wi-Fi).

**Phase 7: Working calibration**
- **Goal**: Real room measurement and correction.
- **Scope**:
  - play the sweep through the assigned sink and record via cpal input
  - FFT deconvolution in `calibration.rs`
  - auto per-speaker delay, trim and PEQ applied to the router
  - export through the existing `dspconfig`
  - real progress in `/calibration/status`
- **Success signal**: Measured delays match the physical distance to within 0.5 ms. Trims bring speakers within ±1 dB at the mic position.

**Phase 8: Sendspin sink**
- **Goal**: Reach the ESPHome / Music Assistant hardware ecosystem.
- **Scope**: Sendspin server role behind `SpeakerSink`, one channel per client. Pin to the tested spec version.
- **Success signal**: An ESPHome Sendspin device plays its channel in sync with the cpal sink (measured).

**Phase 9: AES67 sink (stretch)**
- **Goal**: Prosumer and pro-ish hardware.
- **Scope**: an RTP multicast stream with AES67 profile, PTP clock alignment, SAP/mDNS announcement.
- **Success signal**: A PipeWire AES67 receiver plays the stream.

**Phase 10: Stereo-zone adapter (stretch)**
- **Goal**: Include AirPlay/DLNA speakers honestly.
- **Scope**: a downmix-to-stereo sink with `discrete_channels: false` (it can't be assigned surround positions), labelled "Stereo zone" in clients.
- **Success signal**: An AirPlay 2 receiver (e.g. Shairport Sync) plays the downmix. The UI blocks assigning it as a surround channel.

### Parallelism Notes

- **Phases 3 and 5 can run in parallel** after Phase 2. Persistence and client wiring don't depend on network timing.
- **Phases 6, 7 and 8 are independent** once their dependencies land. Each touches a different sink or subsystem behind the same trait.
- **Phases 9 and 10 are optional stretch work.** They can be dropped without affecting the hypothesis.
- **Phases 1 → 2 → 3 → 4 are the critical path to the MVP.**

---

## Decisions Log

| Decision | Choice | Alternatives | Rationale |
|----------|--------|--------------|-----------|
| Phase 2 device opening | Open a device wide enough for its routes, in the best supported sample format (f32 > i32 > i16) | Default config only; per-id channel suffix | HDMI and interfaces default to stereo; raw ALSA devices refuse f32 |
| Phase 2 multi-sink pacing | First routed sink is master; others take what fits and count overruns | Per-sink fill targets | Drift correction belongs to Phase 3; overruns make drift visible meanwhile |
| Phase 3 clock estimation | Offset from NTP one-way bounds (tightest request/reply readings), drift from the bounds of each half-window | Least-squares fit over the fastest quarter | The fit missed < 1 ms in simulation (1.5 ms, 286 ppm off); bounds are immune to queuing delay, giving 0.62 ms worst case |
| Phase 3 local sink timing | Sinks report when each buffer's first frame is heard; the engine aligns each sink's start once per run (skip/hold frames) | Play local sinks ASAP | Real device sat 15–75 ms off schedule; aligned it reads ±0.15 ms, a precondition for mixing local and network sinks |
| Phase 3 time-sync transport | Own 36-byte UDP exchange, opt-in `--timesync-port` | NTP/PTP daemons, reuse Snapcast's | Self-contained, no amplification, works for the native RTP speaker; Snapcast sink uses Snapcast's own sync |
| Phase 5 persistence model | TOML file of the *desired* setup, updated per section, atomic rename; unrestorable sections kept with a warning | Snapshot engine state on every save | Routes to an unplugged device must survive restarts and unrelated changes |
| Phase 5 config location | Platform config dir by default, `--config`, `--no-config`; library `AppState::new` never persists | System-wide /etc file | Per-user daemon; tests and embedders must not touch user files |
| Phase 1 decoder | New `core::decode` on symphonia 0.5 (WAV/FLAC); `ffmpeg.rs` stubs kept for the IAMF pipeline | Replace the `ffmpeg.rs` stubs; FFmpeg bindings | Pure Rust, no system FFmpeg; the stub traits return `IamfStreamConfig` and have their own tests |
| Phase 1 output path | rtrb SPSC ring; flush-in-callback for seek; null output for headless/CI | Mutex `VecDeque` (existing `CpalPlaybackStream`); reopening the device per seek | No locks in the audio callback; seeks don't click; tests need no device |
| Scope of "all speakers and protocols" | Pluggable `SpeakerSink` with honest capability tiers | Implement every protocol as surround | AirPlay 2, Cast, Sonos and Bluetooth can't carry discrete channels; claiming otherwise would mislead users |
| First network sink | Snapcast server | Native RTP first; Sendspin first | Largest existing open hardware base (Pi + ESP32 ports); stable protocol. Sendspin is in technical preview |
| Platforms | Cross-platform (Linux, macOS, Windows) | Linux only | User decision; cpal already abstracts ALSA, CoreAudio and WASAPI |
| Audience | Outside users, not just the developer | Personal project | User decision; drives the docs and time-to-first-sound metric |
| Sync target for v1 | ≤ 5 ms p95 wired, ≤ 10 ms Wi-Fi | ±1 ms (roadmap) | Achievable with software timestamping; ±1 ms stays an open question |
| Engine threading | Dedicated real-time thread + lock-free queues | Run in tokio tasks | Real-time audio must not share an async executor or take locks in callbacks |
| Licensing | Implement protocols from specs; no GPL code | Vendor Snapcast code | Keeps Apache-2.0 intact |
| Phase 4 Snapcast role | Audio Ninja is the snapserver; engine clock = server clock; chunk timestamp = pts − bufferMs | Feed an external snapserver per channel | One clock for local and network sinks, no extra process, per-client mono streams |
| Phase 4 Snapcast codec | Mono 16-bit PCM | FLAC, Opus | Every client decodes PCM; FLAC follows for Wi-Fi bandwidth |
| Phase 4 pause with network sinks | Pause flushes every sink (like a seek to the heard position) when any sink sends ahead | Keep queues (local-sink behaviour) | Clients play audio already sent; a flush (codec header) stops them at once and resume refills ahead of time |
| IAMF decode | Deferred to a follow-up PRD | Include in v1 | Depends on a working engine; v1 proves the engine and sinks with PCM content |

---

## Research Summary

**Market Context**
- **IAMF / Eclipsa Audio**: Samsung 2025 TVs, LG 2026 TVs (IAMF, without the brand name), Android and Chrome announced in 2025 (no confirmed shipping status found). Arm is upstreaming libiamf optimizations. ([Google Open Source Blog](https://opensource.googleblog.com/2025/01/introducing-eclipsa-audio-immersive-audio-for-everyone.html), [Arm](https://newsroom.arm.com/blog/eclipsa-audio-google-samsung-arm), [TechRadar](https://www.techradar.com/televisions/lg-clarifies-that-the-new-dolby-atmos-rival-eclipsa-audio-should-work-on-its-tvs-but-lg-is-not-supporting-eclipsa-audio-got-that))
- **Snapcast**: server-timed sync, per-client latency, volume and groups, multiple streams, JSON-RPC control. Several ESP32 client ports support PCM, FLAC and Opus. ([Snapcast](https://github.com/snapcast/snapcast), [Gentoo Wiki](https://wiki.gentoo.org/wiki/Snapcast), [DerPicknicker snapclient](https://github.com/DerPicknicker/snapclient))
- **Sendspin**: Open Home Foundation's open, royalty-free sync protocol. Native to Music Assistant, ESPHome component available, Rust and Python crates, technical preview. ([ESPHome](https://esphome.io/components/sendspin/), [docs.rs](https://docs.rs/crate/sendspin/0.3.4), [Music Assistant docs](https://deploy-preview-584--ohf-music-assistant.netlify.app/player-support/sendspin/))
- **AES67**: PipeWire has supported AES67 and PTP since 1.0. PTP on a Pi 5 caused a known freeze. ESP32-P4 AES67 demo in June 2026. ([mdw](https://www.mdw.ac.at/aesr-lab/docs/A-System/Networked-audio/linux-aes67/), [PipeWire issue](https://gitlab.freedesktop.org/pipewire/pipewire/-/issues/3695), [Espressif](https://developer.espressif.com/blog/2026/06/aes67-audio-over-ip-on-the-esp32-p4/))
- **AirPlay 2**: stereo for Apple TV audio per Apple documentation as quoted by users. Shairport Sync can receive 5.1/7.1. No open multichannel sender found. ([Apple community](https://discussions-cn-prz.apple.com/thread/252391219), [Shairport Sync](https://raw.githubusercontent.com/mikebrady/shairport-sync/master/README.md))
- **Google Cast**: flinging and group sync are closed source; only Open Screen streaming is open. ([Open Screen](https://chromium.googlesource.com/openscreen/+/HEAD/cast/streaming/), [Google support](https://support.google.com/chromecast/answer/6318642))
- **Sonos**: the official API is cloud-based. Local UPnP controls surround settings but has no per-channel streaming evidence. ([Sonos docs](https://docs.sonos.com/docs/control), [SoCo](https://github.com/pwt/SoCo))
- **Auracast / LE Audio**: broadcast works on BlueZ + PipeWire 1.6 with suitable controllers, but needs hand-built stacks. ([Collabora, May 2026](https://collabora.com/news-and-blog/blog/2026/05/05/bluez-powered-auracast-broadcasting-on-genio-700))
- **Room correction**: Dirac and REW use multi-position measurement and editable target curves. ([Dirac](https://www.dirac.com/live/rc/), [Archimago, Jul 2026](https://archimago.blogspot.com/2026/07/room-target-curves-then-now-and-options.html))

**Technical Context**
- **Reusable**:
  - `Renderer` / `ReferenceRenderer` (`crates/core/src/render.rs:61-172`)
  - `AudioBlock` and `SpeakerDescriptor` with a per-speaker `latency` (`crates/core/src/lib.rs:58-131`)
  - VBAP, HOA, HRTF and loudness with tests (`crates/core/tests/`)
  - `CpalPlaybackStream` (`crates/core/src/output.rs:470-528`)
  - UDP/RTP sender/receiver with FEC and loss stats (`crates/core/src/network.rs:26-259`)
  - CamillaDSP and BruteFIR export (`crates/core/src/dspconfig.rs:103,202`)
  - sweep, MLS and PEQ design (`crates/core/src/calibration.rs:65-218`)
- **Replace**:
  - `PtpClock` (single offset, no protocol; `sync.rs:29-80`)
  - the bincode-f32 RTP payload without timestamps (`transport.rs:229-248`)
  - the `StubDemuxer`/`StubDecoder` stubs (`ffmpeg.rs:47-101`)
  - simulated meters (`daemon/src/api.rs:421`)
  - the placeholder mDNS and BLE scanning (`network.rs:186`, `ble.rs:359`)
- **Fix**: the cpal stream always uses the default device and locks a mutex in the audio callback. The `audio-backends` feature isn't enabled by the daemon.
- **Daemon**: an axum + tokio REST API with engine state behind `RwLock` (`crates/daemon/src/engine.rs`); no real-time thread exists.
- **Clients**: the GUI and CLI already call transport, layout, I/O, calibration and stats endpoints. The GUI redesign plan prepares honest unavailable states.

---

*Generated: 2026-12-23T20:51:58+05:30*
*Status: DRAFT - needs validation*
