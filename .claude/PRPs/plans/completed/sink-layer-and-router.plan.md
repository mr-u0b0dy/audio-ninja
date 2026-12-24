# Plan: Sink Layer + Channel Router (PRD Phase 2)

## Summary
Replace the Phase 1 single-output path with a protocol-agnostic `SpeakerSink` layer in `core`, plus a `ChannelRouter` that maps each layout speaker to a channel on a sink, with per-speaker trim (dB) and delay (ms).
- **Sinks:** local cpal devices (selected *by name*, any channel count) and a null sink with any channel count (`null:8`) for headless use and tests.
- **Engine:** drives several sinks at once, independently of whether a file is loaded. That makes a per-speaker test tone possible, which confirms the wiring.
- **API:** sink list, default-sink selection, routing get/set and test tone.

## User Story
As an enthusiast with a multichannel interface (or several), I want to tell Audio Ninja which output channel each speaker is wired to, trim its level and delay it, and hear a test tone on one speaker at a time, so that my 5.1 layout plays on the right speakers.

## Problem → Solution
Phase 1 sends the renderer output to the *default* device with `fit_channels`; device selection is ignored; speakers have no wiring → sinks listed and selectable by stable id; explicit speaker → (sink, channel, trim, delay) routes; test tone per speaker.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: Phase 2 — Sink layer + local cpal sink
- **Estimated Files**: ~14

---

## UX Design

### Before
```
GET  /output/devices → ids "output_0..n" (index-based), channels hard-coded 2
POST /output/select  → stored, ignored by the engine
5.1 file on a 6-ch device → works only if the device is the system default
No way to say "SL is wired to channel 5 of my USB interface"
```

### After
```
GET  /sinks                → [{id:"cpal:Scarlett 18i20", channels:18, capabilities:{discrete_channels:true…}}, {id:"null"…}]
POST /sinks/default {sink_id}          → auto-mode output goes there (also set by /output/select)
POST /routing {routes:[{speaker_id:"SL", sink_id:"cpal:Scarlett 18i20", channel:4, trim_db:-2, delay_ms:3.5}, …]}
GET  /routing              → {mode:"manual"|"auto", routes:[…]}
POST /routing/test-tone {speaker_id:"SL"}  → tone on SL only;  {speaker_id:null} stops
GET  /stats/audio-levels   → per_speaker_db now really per speaker (manual mode)
```

### Interaction Changes
| Touchpoint | Before | After | Notes |
|---|---|---|---|
| Output device | default only | any device by stable id `cpal:<name>` | `/output/select` now also sets the default sink |
| Speaker wiring | none | `/routing` | empty routes = auto mode (Phase 1 behaviour) |
| Trim / delay | none | per route, −60…+12 dB, 0…500 ms | applied in the router |
| Test tone | none | `/routing/test-tone` | 1 kHz, −20 dBFS, plays while transport is not playing |
| Layout change | — | routes for removed speakers are dropped (warned) | |

---

## Mandatory Reading
| Priority | File | Why |
|---|---|---|
| P0 | `crates/daemon/src/audio_engine/mod.rs` | Engine to restructure (Session vs outputs) |
| P0 | `crates/daemon/src/audio_engine/output.rs` | Ring/flush/null/cpal logic moving to `core::sink` |
| P0 | `crates/core/src/meter.rs` | `fit_channels` (used for bed → layout mapping) |
| P1 | `crates/core/src/output.rs:300-392` | cpal device enumeration (names, channels, rates) |
| P1 | `crates/daemon/src/api.rs` (`set_layout`, `select_output_device`, levels) | Handlers that must notify the engine |
| P1 | `crates/core/src/lib.rs:28-118` | `SpeakerLayout`, `SpeakerDescriptor` (34 literals — do not add fields) |

## Patterns to Mirror
Same as Phase 1 (`.claude/PRPs/plans/completed/realtime-engine-core.plan.md`):
- thiserror enums in core, SPDX headers, `//!` docs
- daemon handlers return `ApiError = (StatusCode, Json<ErrorResponse>)` through `error_response`
- the engine is commanded through `AudioEngineHandle`, and the snapshot is published under a Mutex
- the consumer side never locks, allocates or logs

---

## Files to Change
| File | Action | Justification |
|---|---|---|
| `crates/core/Cargo.toml` | UPDATE | `rtrb` dependency (sinks move to core) |
| `crates/core/src/lib.rs` | UPDATE | `pub mod router; pub mod sink;` |
| `crates/core/src/sink/mod.rs` | CREATE | `SpeakerSink` trait, `SinkInfo`, `SinkCapabilities`, `SinkKind`, `SinkShared`, `SinkError`, `list_sinks`, `open_sink`, ring consumer |
| `crates/core/src/sink/null.rs` | CREATE | `NullSink` (any channel count, real-time paced) |
| `crates/core/src/sink/cpal_sink.rs` | CREATE | `CpalSink` by device name (`audio-backends`) |
| `crates/core/src/router.rs` | CREATE | `Route`, `ChannelRouter`, `DelayLine`, validation |
| `crates/core/tests/router_tests.rs` | CREATE | mapping, trim, delay, summing, validation |
| `crates/core/tests/sink_tests.rs` | CREATE | null sink pacing, flush, list/open |
| `crates/daemon/src/audio_engine/output.rs` | DELETE | superseded by `core::sink` |
| `crates/daemon/src/audio_engine/mod.rs` | UPDATE | `Outputs` (sinks + router) separate from `Session`; multi-sink fill; test tone; new commands |
| `crates/daemon/src/api.rs` | UPDATE | `/sinks`, `/sinks/default`, `/routing`, `/routing/test-tone`; layout + output/select notify engine; per-speaker levels |
| `crates/daemon/src/main.rs` | UPDATE | routes |
| `crates/daemon/tests/api_tests.rs`, `routing_tests.rs` | UPDATE/CREATE | HTTP tests incl. 5.1 → `null:8` channel mapping |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md` | UPDATE | document |

## NOT Building
- Presentation timestamps, cross-sink clock-drift correction (Phase 3). Sinks in different clock domains will drift; sinks other than the master drop audio if full and count `overruns`.
- Network sinks (Phases 4+), stereo-zone downmix sinks (Phase 10). The `discrete_channels` capability is enforced now so they slot in later.
- Persisting routing/layout (Phase 5).
- Resampling per sink (all sinks open at the file's rate, or 48 kHz with no file).
- Object/VBAP rendering to arbitrary layouts: the bed maps to layout speakers **by index** after `fit_channels(bed, layout.len())`.

---

## Step-by-Step Tasks

### Task 1: `core::sink`
- Move `OutputShared` → `SinkShared` (same fields + `overruns: AtomicU64`), `consume_into` (now `pub(crate)`), ring capacity, flush logic from the daemon.
- ```rust
  #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)] #[serde(rename_all="snake_case")]
  pub enum SinkKind { LocalDevice, Null }
  #[derive(Clone, Debug, PartialEq, Serialize)]
  pub struct SinkCapabilities { pub discrete_channels: bool, pub max_channels: usize, pub sample_rates: Vec<u32> }
  #[derive(Clone, Debug, PartialEq, Serialize)]
  pub struct SinkInfo { pub id: String, pub name: String, pub kind: SinkKind, pub channels: usize,
                        pub capabilities: SinkCapabilities, pub clock_domain: String, pub is_default: bool }
  pub trait SpeakerSink: Send {
      fn info(&self) -> &SinkInfo;
      fn channels(&self) -> usize;
      fn sample_rate(&self) -> u32;
      fn shared(&self) -> &Arc<SinkShared>;
      fn queued_frames(&self) -> usize;
      fn capacity_frames(&self) -> usize;
      /// Interleaved, `channels()` wide. Never blocks; returns frames accepted.
      fn write_interleaved(&mut self, samples: &[f32]) -> usize;
      fn latency(&self) -> Duration; // device buffer estimate; ring excluded
  }
  pub fn list_sinks() -> Vec<SinkInfo>;                       // "null", "null:8", + cpal devices
  pub fn default_sink_id() -> Option<String>;                 // "cpal:<default device>" if any
  pub fn open_sink(id: &str, sample_rate: u32) -> Result<Box<dyn SpeakerSink>, SinkError>;
  ```
- Sink ids: `null` (2 ch), `null:<n>` (1…64 ch), `cpal:<device name>`. `clock_domain`: `"system"` for null, `"cpal:<name>"` for devices.
- cpal: find the device whose `name()` matches; channels = `default_output_config().channels()`; capabilities.sample_rates from `supported_output_configs` (as `core::output` does); `max_channels` = max over supported configs.
- **GOTCHA**: `cpal::Device::name()` can fail → skip that device. Devices with duplicate names: keep the first, suffix later ones `#2`.
- **VALIDATE**: `sink_tests.rs` — null pacing, `null:8` has 8 channels, flush empties, unknown id → `SinkError::NotFound`, write returns accepted frames when full.

### Task 2: `core::router`
- ```rust
  #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
  pub struct Route { pub speaker_id: String, pub sink_id: String, pub channel: usize,
                     #[serde(default)] pub trim_db: f32, #[serde(default)] pub delay_ms: f32 }
  pub const TRIM_RANGE_DB: RangeInclusive<f32> = -60.0..=12.0;
  pub const MAX_DELAY_MS: f32 = 500.0;
  #[derive(Debug, thiserror::Error)] pub enum RouteError { UnknownSpeaker(String), UnknownSink(String),
      ChannelOutOfRange{..}, NotDiscrete(String), OutOfRange(String), Duplicate(String) }
  pub struct SinkSlot { pub id: String, pub channels: usize, pub discrete: bool }
  pub fn validate_routes(routes: &[Route], speakers: &[String], sinks: &[SinkSlot]) -> Result<(), RouteError>;
  pub struct ChannelRouter { … }
  impl ChannelRouter {
      pub fn new(routes: &[Route], speakers: &[String], sinks: &[SinkSlot], sample_rate: u32) -> Result<Self, RouteError>;
      /// `bed` has one channel per layout speaker (in `speakers` order). Fills `out[i]`
      /// (one AudioBlock per sink, `sinks[i].channels` wide, resized as needed).
      pub fn process(&mut self, bed: &AudioBlock, out: &mut Vec<AudioBlock>);
  }
  ```
- Each speaker appears in at most one route (`Duplicate`); several speakers may share a sink channel (summed). Delay = per-route ring of `ceil(delay_ms·sr/1000)+1` samples, preallocated. Trim = `10^(dB/20)`.
- **VALIDATE**: `router_tests.rs` — 6 speakers → `null:8` channels 0..5 swapped order; trim −6 dB halves amplitude (±1e-3); 10 ms delay at 48 kHz shifts by 480 samples across block boundaries; two speakers to one channel sum; unrouted speaker silent; each validation error.

### Task 3: Engine restructure
- `Outputs { sinks: Vec<Box<dyn SpeakerSink>>, sample_rate, router: Option<ChannelRouter>, routes: Vec<Route>, default_sink: String }`, separate from `Session` (file). Master sink = `sinks[0]` drives position and fill pacing; others accept what fits, the remainder counted as `overruns`.
- New commands: `SetLayout(Vec<String>)`, `SetRouting(Vec<Route>, Reply<()>)`, `SetDefaultSink(String, Reply<()>)`, `TestTone(Option<String>, Reply<()>)`.
- `rebuild_outputs(sample_rate)`: needed sink ids = unique `routes[].sink_id` (manual) or `[default_sink]` (auto); reuse open sinks with the same id+rate, open others; master = the sink of the first route (manual) or the default sink. After a rebuild, `played_base = 0`, `seek_base = current position`.
- Called on: Load (rate may change), SetRouting, SetDefaultSink, and a test tone without any sinks.
- Signal path: `render` → bed = `fit_channels(rendered, layout.len())` (manual) → `router.process` → per-sink blocks → measure output levels per **speaker** from the bed (after trim) → write. Auto mode keeps Phase 1 (`fit_channels(rendered, sink0.channels)`).
- Test tone: generator state (phase); while active, the engine is in a `Testing` play state that fills the sinks with a 1 kHz −20 dBFS sine on the target speaker's bed channel (auto mode: output channel = index of the speaker in the layout, else channel 0). Play/Load stop the tone. Stopping the tone halts and flushes.
- Snapshot gains `sinks: Vec<SinkStatus{id, channels, queued_frames, underruns, overruns, master}>`, `routing_mode`, `routes`, `layout_speakers`, `test_tone`, `speaker_levels: Vec<(String, ChannelLevels)>` (manual mode).
- `OutputKind` now picks the default sink id: `Null` → `"null"`, `Cpal` → `default_sink_id()` (error if none), `Auto` → cpal default or `"null"`.

### Task 4: API
- `GET /api/v1/sinks` → `{ "sinks": [SinkInfo], "default_sink": id, "active": [SinkStatus] }`. In `--output null` mode cpal devices are still listed.
- `POST /api/v1/sinks/default {sink_id}` → 200 / 404 unknown / 409 cannot open.
- `GET /api/v1/routing` → `{ mode, routes, speakers }`; `POST /api/v1/routing {routes}` → validate against layout speakers (from `EngineState.layout`; error 409 "set a layout first" if routes non-empty and no layout) and `list_sinks()` → 200 / 400 `{error}`.
- `POST /api/v1/routing/test-tone {speaker_id: string|null}` → 200 / 404 unknown speaker / 409 while playing.
- `set_layout` → also sends `SetLayout(ids)`; engine drops routes for removed speakers.
- `select_output_device` → maps the selected `OutputDevice.name` to `cpal:<name>` and sends `SetDefaultSink` (failure → logged, select still succeeds as before).
- `/stats/audio-levels` → `per_speaker_db` from `speaker_levels` in manual mode; add `speakers: [{speaker_id, peak_db, rms_db, clipped}]`.
- `/output/devices` keeps working (unchanged).

### Task 5: Tests, docs
- daemon `routing_tests.rs`: set the 5.1 layout; route to `null:8` with a permuted channel order; test-tone SL → output levels show tone only on SL's sink channel; trim −6 dB → that speaker's level −26 dB on a −20 dB tone; invalid routes → 400; delete speaker from layout drops its route.
- Docs: API reference + openapi; known limitations (drift across clock domains, no per-sink resampling).

## Validation Commands
```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude audio-ninja-gui --all-targets --all-features -- -D warnings
cargo clippy -p audio-ninja-daemon --no-default-features --all-targets -- -D warnings
cargo test --workspace --exclude audio-ninja-gui --all-features --lib --test '*' -- --skip e2e_ --test-threads=1
```
Manual (silent): `--output cpal`, `GET /sinks` lists real devices with true channel counts; routing to a real device opens it (`active` shows it). Audible checks (5.1 on a 6-ch device, trim/delay by ear, 1 h soak) are left to the user.

## Acceptance Criteria
- [ ] 5.1 renders onto a 6+-channel sink with the configured channel order (verified on `null:8` via levels; on hardware by ear)
- [ ] trim and delay are applied (unit-tested, sample-exact)
- [ ] the test tone reaches exactly one speaker
- [ ] sink list/default/routing endpoints are documented and tested
- [ ] no underruns in the engine tests; CI-parity checks pass

## Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Multi-device drift (different clocks) | H (when used) | M | Documented; master-paced; overruns counted; Phase 3 fixes |
| Device names unstable across OS/backends | M | L | Name-based ids beat index ids; duplicate suffixing |
| Engine complexity growth | M | M | `Outputs` / `Session` split; unit tests per concern |
