# Plan: Real-time Engine Core (PRD Phase 1)

## Summary
Make audio actually flow through the daemon. A dedicated engine thread decodes a file (symphonia: WAV/FLAC/PCM), runs `ReferenceRenderer` per block, meters every channel (peak + RMS), and pushes samples through a lock-free SPSC ring to an output: cpal on the default device, or a real-time-paced null output for headless/CI. The REST transport endpoints become commands to that thread; `/stats/audio-levels` serves real meters (the jitter simulation is deleted); a new `GET/POST /api/v1/processing` drives the renderer setters.

## User Story
As an enthusiast running the daemon, I want Play to actually play my file through my speakers with honest meters and working seek, so that Audio Ninja is something I can use and evaluate rather than a state machine.

## Problem → Solution
`EngineState::play()` only flips `transport_state` (`crates/daemon/src/engine.rs:159-170`); position never advances; meters are `SystemTime`-nanosecond jitter (`api.rs:420-457`); WAV/FLAC metadata is hand-parsed and wrong for files with extra chunks (assumes 44-byte header, `engine.rs:207-235`) → a real decode → render → meter → output loop on its own thread, with position driven by frames the output actually consumed.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: Phase 1 — Real-time engine core
- **Estimated Files**: 18 (9 create, 9 update) incl. docs

---

## UX Design

### Before
```
POST /transport/play  → 200, nothing audible
GET  /playback-status → position: 0 forever
GET  /stats/audio-levels → -12 ± random jitter while "Playing"
Seek → stores a number nobody reads
```

### After
```
POST /transport/load-file {path} → 200 {sample_rate, channels, total_frames, codec}
POST /transport/play  → audio from default device (or silence-paced null output)
GET  /playback-status → position advances at real time; seek jumps audibly
GET  /stats/audio-levels → real per-channel peak/RMS dBFS (−20 dBFS tone reads −20 ± 0.5)
GET/POST /processing  → loudness / DRC / headroom / binaural, applied live
```

### Interaction Changes
| Touchpoint | Before | After | Notes |
|---|---|---|---|
| `POST /transport/load-file` | hand-parsed header, 400 with no reason | symphonia probe; 400 body `{error}` with reason | response gains `channels`, `codec`, `total_frames` |
| `POST /transport/play` | flag only | starts output; 409 `{error}` if no file loaded or device refuses | was 200 always |
| `POST /transport/seek` | stores number | engine seeks decoder, flushes ring | position unit stays *frames* (field name `position`) |
| `GET /stats/audio-levels` | simulated | real, from engine snapshot | legacy fields kept for GUI; new `channels[]` array |
| `GET/POST /processing` | n/a | new | see Task 8 schema |
| daemon CLI | — | `--output auto\|cpal\|null` | `auto` = cpal if a default device exists, else null |

---

## Mandatory Reading

| Priority | File | Lines | Why |
|---|---|---|---|
| P0 | `crates/daemon/src/engine.rs` | all (408) | State being replaced/extended; metadata parsers to delete |
| P0 | `crates/daemon/src/api.rs` | 178-205, 413-458, 606-623, 686-712 | Transport, levels, load, seek, playback-status handlers |
| P0 | `crates/core/src/render.rs` | 30-60, 66-240 | `RenderOptions` defaults (loudness ON by default!), renderer setters, render order |
| P0 | `crates/daemon/tests/api_tests.rs` | 1-130, 680-800, 912-930 | Test router construction, WAV fixtures, audio-levels contract |
| P1 | `crates/daemon/src/main.rs` | all (134) | Args, AppState construction, router |
| P1 | `crates/daemon/src/lib.rs` | all | `AppState` definition |
| P1 | `crates/core/src/output.rs` | 393-560 | Existing cpal stream (Mutex in callback — do NOT reuse for engine path); `SendSyncStream` wrapper |
| P1 | `crates/core/src/loudness.rs` | 63-90, 146-200, 260-350 | Meter/normalizer/limiter semantics |
| P2 | `crates/core/src/lib.rs` | 1-30, 119-141 | Module list, `AudioBlock` (channel-major) |
| P2 | `crates/core/src/hrtf.rs` | 264-298 | Binaural output is `input.len()+32` long (length bug) |
| P2 | `.github/workflows/ci.yml` | 85-212 | `--all-features`, ALSA installed, `--test-threads=1`, ubuntu+macos |

## External Documentation

| Topic | Source | Key Takeaway |
|---|---|---|
| symphonia | https://docs.rs/crate/symphonia/latest | Pure-Rust demux/decode. **Use 0.5.x** (0.6 needs MSRV 1.85 and changed buffer APIs). Features `wav`, `flac`, `pcm` |
| rtrb | https://docs.rs/crate/rtrb/latest | Wait-free SPSC ring; `RingBuffer::<f32>::new(cap)` → `(Producer, Consumer)`; `write_chunk_uninit`/`read_chunk` for bulk; `slots()` for free/available count |
| cpal 0.15 | already in tree | `StreamConfig { channels, sample_rate: SampleRate(u32), buffer_size: Default }`; callback `FnMut(&mut [f32], &OutputCallbackInfo)` — no allocation/locking inside |

```
KEY_INSIGHT: symphonia 0.5 decode loop = probe → format.default_track() → codecs().make(&params) → loop { format.next_packet(); decoder.decode(&pkt) → AudioBufferRef; SampleBuffer<f32>::copy_interleaved_ref }.
APPLIES_TO: Task 2 (decode.rs)
GOTCHA: next_packet() signals EOF as Err(Error::IoError(e)) with e.kind()==UnexpectedEof — treat as Ok(None), not an error. Error::ResetRequired → recreate decoder. DecodeError → skip packet, don't abort. Packets may belong to other tracks — filter by track_id.

KEY_INSIGHT: seeking = format.seek(SeekMode::Accurate, SeekTo::TimeStamp { ts, track_id }) then decoder.reset(); the returned SeekedTo.actual_ts may be earlier than requested → discard (required_ts - actual_ts) frames from the next decoded buffers.
APPLIES_TO: Task 2 seek()
GOTCHA: n_frames may be None for some streams → report total_frames as null/0, don't panic.

KEY_INSIGHT: rtrb Producer/Consumer are Send but not Clone; move Consumer into the cpal closure.
APPLIES_TO: Task 5 output
GOTCHA: std::sync::mpsc::Sender is Sync only since Rust 1.72 — workspace declares rust-version 1.70; bump it (Task 1).
```

---

## Patterns to Mirror

### NAMING_CONVENTION
```rust
// SOURCE: crates/core/src/ffmpeg.rs:5-13 — module error enums via thiserror, "<Area>Error"
#[derive(Debug, thiserror::Error)]
pub enum FfmpegError {
    #[error("initialization error: {0}")]
    Init(String),
    #[error("decode error: {0}")]
    Decode(String),
```
Every file starts with `// SPDX-License-Identifier: Apache-2.0` then a `//!` module doc.

### ERROR_HANDLING (daemon)
```rust
// SOURCE: crates/daemon/src/engine.rs:316-321 — engine methods return Result<_, String>
pub fn load_audio_file(&mut self, file_path: &str) -> Result<(), String> {
    let path = PathBuf::from(file_path);
    if !path.exists() {
        return Err(format!("File not found: {}", file_path));
    }
```
```rust
// SOURCE: crates/daemon/src/api.rs:47-50 — existing (unused) error body type; USE IT for new 4xx bodies
#[derive(Serialize)]
pub struct ErrorResponse {
    error: String,
}
```
Handlers return `Result<Json<serde_json::Value>, StatusCode>` (api.rs:607-623). For new/changed handlers that need a reason, return `Result<Json<Value>, (StatusCode, Json<ErrorResponse>)>`.

### LOGGING_PATTERN
```rust
// SOURCE: crates/daemon/src/main.rs:17,61 — tracing macros in daemon
use tracing::info;
info!("Audio Ninja Daemon starting...");
```
Core has **no** tracing dependency — core returns errors, daemon logs. Replace `eprintln!` at `api.rs:619` with `warn!`. Never log from the cpal callback (count underruns in an `AtomicU64` instead).

### STATE_PATTERN
```rust
// SOURCE: crates/daemon/src/lib.rs — shared state behind Arc<RwLock<_>>
#[derive(Clone)]
pub struct AppState {
    pub engine: Arc<RwLock<EngineState>>,
    pub started_at: Instant,
}
```

### HANDLER_PATTERN
```rust
// SOURCE: crates/daemon/src/api.rs:686-697
pub async fn transport_seek(State(state): State<AppState>, Json(req): Json<SeekRequest>) -> StatusCode {
    let mut engine = state.engine.write().await;
    if engine.playback.file_path.is_none() {
        return StatusCode::BAD_REQUEST;
    }
    engine.seek(req.position);
    StatusCode::OK
}
```

### TEST_STRUCTURE
```rust
// SOURCE: crates/daemon/tests/api_tests.rs:17-28 — tests build AppState + Router by hand, then oneshot
fn create_test_app() -> Router {
    let engine_state = EngineState::new();
    let app_state = AppState { engine: Arc::new(RwLock::new(engine_state)), started_at: Instant::now() };
    Router::new().route("/api/v1/status", get(audio_ninja_daemon::api::status)) /* ... */
```
```rust
// SOURCE: crates/core/tests/loudness_render_tests.rs:1-12 — core integration tests: free helper fns + #[test]
use audio_ninja::render::{ReferenceRenderer, RenderOptions, Renderer};
fn peak_linear(samples: &[f32]) -> f32 { samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max) }
```

---

## Files to Change

| File | Action | Justification |
|---|---|---|
| `Cargo.toml` | UPDATE | `rust-version = "1.77"`; workspace deps `symphonia`, `rtrb`, `hound` |
| `crates/core/Cargo.toml` | UPDATE | add `symphonia`; dev-deps `hound`, `tempfile` |
| `crates/core/src/lib.rs` | UPDATE | `pub mod decode; pub mod meter;` |
| `crates/core/src/decode.rs` | CREATE | `FileDecoder` (symphonia) → `AudioBlock`s, seek, info |
| `crates/core/src/meter.rs` | CREATE | `ChannelLevels`, `measure_block`, `linear_to_dbfs`, `fit_channels` (ITU fold-down) |
| `crates/core/src/render.rs` | UPDATE | binaural output trimmed to input frame length |
| `crates/core/tests/decode_tests.rs` | CREATE | decode/seek/EOF tests with hound-generated fixtures |
| `crates/core/tests/meter_tests.rs` | CREATE | −20 dBFS sine reads −20 ± 0.5, silence floor, clip flag, fold-down |
| `crates/daemon/Cargo.toml` | UPDATE | `rtrb`; feature `audio-backends` (default) → `audio-ninja/audio-backends`; dev-dep `hound` |
| `crates/daemon/src/audio_engine/mod.rs` | CREATE | `AudioEngine` handle, `Command`, `EngineSnapshot`, engine thread loop |
| `crates/daemon/src/audio_engine/output.rs` | CREATE | `OutputKind`, `NullOutput`, `CpalOutput` (rtrb-fed), `OutputStats` |
| `crates/daemon/src/processing.rs` | CREATE | `ProcessingConfig` (serde), validation, apply to `ReferenceRenderer` |
| `crates/daemon/src/engine.rs` | UPDATE | hold engine handle; transport methods send commands; delete hand parsers |
| `crates/daemon/src/api.rs` | UPDATE | transport/load/seek/status/levels via engine; `/processing` handlers |
| `crates/daemon/src/lib.rs` | UPDATE | `pub mod audio_engine; pub mod processing;` `AppState::new(OutputKind)` |
| `crates/daemon/src/main.rs` | UPDATE | `--output` arg; register `/api/v1/processing` GET+POST |
| `crates/daemon/tests/api_tests.rs` | UPDATE | `AppState::new(OutputKind::Null)`; real-sample WAV fixtures; changed play status |
| `crates/daemon/tests/engine_tests.rs` | CREATE | end-to-end play/seek/pause/EOF/meter via HTTP with null output |
| `docs-site/src/api/reference.md` | UPDATE | changed/new endpoints, `--output`, known limitations |

## NOT Building

- `SpeakerSink` trait, `ChannelRouter`, per-speaker trim/delay, selected-device output — **Phase 2**. Phase 1 outputs to the *default* cpal device only.
- Resampling. The output opens at the file's sample rate; if the device refuses, Play returns 409 with the reason.
- Presentation timestamps, network transport, sync — Phases 3/4.
- Live input / `TransportMode::LiveStream` / `Mixed` capture — unchanged (mode endpoint still stores the value).
- Persistence of processing settings — Phase 5.
- Fixing `LoudnessNormalizer`'s per-block gain riding (measures each block independently → pumps) or the negative DRC auto-makeup in `ReferenceRenderer::enable_drc_with_params` (`render.rs`: makeup = `threshold*(ratio-1)/ratio` < 0). Both are *exposed* via `/processing` but documented as known issues; loudness defaults OFF. File follow-ups.
- IAMF decoding / the `ffmpeg.rs` stubs: left intact (they serve `IamfPipeline` and its tests); the new decoder is a separate `decode.rs`.
- MP3/AAC/Vorbis (symphonia features can be added later with no code change).
- GUI changes (the GUI plan consumes these endpoints).
- The fake `/stats/network` estimate (Phase 4 replaces it with real sink stats).

---

## Step-by-Step Tasks

### Task 1: Dependencies and MSRV
- **ACTION**: Update manifests.
- **IMPLEMENT**:
  - Root `Cargo.toml`: `rust-version = "1.77"` (axum 0.8 needs 1.75, tauri 2 needs 1.77, mpsc `Sender: Sync` needs 1.72). Under `[workspace.dependencies]` add:
    ```toml
    # Audio engine
    symphonia = { version = "0.5", default-features = false, features = ["wav", "flac", "pcm"] }
    rtrb = "0.3"
    hound = "3.5"
    ```
  - `crates/core/Cargo.toml` `[dependencies]`: `symphonia = { version = "0.5", default-features = false, features = ["wav", "flac", "pcm"] }` (core uses explicit versions, not workspace deps — keep that style). `[dev-dependencies]`: `hound = "3.5"`, `tempfile = "3.12"`.
  - `crates/daemon/Cargo.toml`: `rtrb.workspace = true`; dev-deps `hound.workspace = true`; add
    ```toml
    [features]
    default = ["audio-backends"]
    audio-backends = ["audio-ninja/audio-backends"]
    ```
- **GOTCHA**: `audio-backends` pulls cpal → ALSA headers on Linux. CI installs `libasound2-dev` in every job; local devs need it too (note in docs).
- **VALIDATE**: `cargo build -p audio-ninja -p audio-ninja-daemon` and `cargo build -p audio-ninja-daemon --no-default-features` both succeed.

### Task 2: `core::decode` — FileDecoder
- **ACTION**: Create `crates/core/src/decode.rs`; add `pub mod decode;` to `lib.rs` (alphabetical, after `control`).
- **IMPLEMENT**:
  ```rust
  #[derive(Debug, thiserror::Error)]
  pub enum DecodeError {
      #[error("open error: {0}")] Open(String),
      #[error("unsupported format: {0}")] Unsupported(String),
      #[error("decode error: {0}")] Decode(String),
      #[error("seek error: {0}")] Seek(String),
  }

  #[derive(Clone, Debug, PartialEq, serde::Serialize)]
  pub struct MediaInfo {
      pub sample_rate: u32,
      pub channels: usize,
      pub total_frames: Option<u64>,
      pub codec: String,   // symphonia CodecDescriptor short_name, e.g. "pcm_s16le", "flac"
  }

  pub struct FileDecoder { /* format: Box<dyn FormatReader>, decoder: Box<dyn symphonia::core::codecs::Decoder>,
                              track_id: u32, info: MediaInfo, pending: Vec<Vec<f32>> (channel-major leftover),
                              sample_buf: Option<SampleBuffer<f32>>, skip_frames: u64, position: u64 } */

  impl FileDecoder {
      pub fn open(path: &std::path::Path) -> Result<Self, DecodeError>;
      pub fn info(&self) -> &MediaInfo;
      pub fn position(&self) -> u64;   // frames delivered so far
      /// Fill exactly `frames` frames (fewer only at EOF). Ok(None) at EOF with nothing left.
      pub fn read_block(&mut self, frames: usize) -> Result<Option<crate::AudioBlock>, DecodeError>;
      pub fn seek(&mut self, frame: u64) -> Result<u64, DecodeError>; // returns actual frame
  }
  ```
  - `open`: `File::open` → `MediaSourceStream::new(Box::new(file), Default::default())`; `Hint` with file extension; `symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())`. Track = `format.default_track()` (or first with `codec != CODEC_TYPE_NULL`). `sample_rate` from `codec_params.sample_rate` (else `Unsupported`), `channels` from `codec_params.channels.map(|c| c.count())` (else `Unsupported`), `total_frames = codec_params.n_frames`, codec name via `symphonia::default::get_codecs().get_codec(params.codec).map(|d| d.short_name)`.
  - `read_block`: drain `pending` first; while short, `next_packet()`: skip other track ids; EOF (`Error::IoError` with `UnexpectedEof`) → stop; `Error::ResetRequired` → recreate decoder and continue; `decode()` → `Err(Error::DecodeError(_))` skip packet; convert with a reused `SampleBuffer<f32>` (recreate only when capacity too small) + `copy_interleaved_ref`; de-interleave into `pending`, honouring `skip_frames`. Every returned channel has equal length.
  - `seek(frame)`: clamp to `total_frames` if known; `format.seek(SeekMode::Accurate, SeekTo::TimeStamp { ts: frame, track_id })`; `decoder.reset()`; clear `pending`; `skip_frames = frame.saturating_sub(seeked.actual_ts)`; `position = frame`. Seeking to/after the end sets an EOF flag so the next read returns `Ok(None)`.
- **MIRROR**: NAMING_CONVENTION.
- **IMPORTS**: `symphonia::core::{audio::SampleBuffer, codecs::{DecoderOptions, CODEC_TYPE_NULL}, errors::Error as SymError, formats::{FormatOptions, FormatReader, SeekMode, SeekTo}, io::MediaSourceStream, meta::MetadataOptions, probe::Hint}`.
- **GOTCHA**: WAV/FLAC timestamps are frame-based (time_base 1/sample_rate) — `ts == frame`, don't go via seconds. No per-sample allocation.
- **VALIDATE**: Task 4 tests.

### Task 3: `core::meter`
- **ACTION**: Create `crates/core/src/meter.rs`; `pub mod meter;` in `lib.rs`.
- **IMPLEMENT**:
  ```rust
  pub const DBFS_FLOOR: f32 = -120.0;
  #[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
  pub struct ChannelLevels { pub peak_db: f32, pub rms_db: f32, pub clipped: bool }
  impl Default for ChannelLevels { /* floor, floor, false */ }
  pub fn linear_to_dbfs(x: f32) -> f32 { if x <= 0.0 { DBFS_FLOOR } else { (20.0 * x.log10()).max(DBFS_FLOOR) } }
  pub fn measure_block(block: &AudioBlock) -> Vec<ChannelLevels>;
  pub fn measure_into(block: &AudioBlock, out: &mut Vec<ChannelLevels>); // reuses `out`, used by engine
  /// Map `block` onto `dst_channels`: equal → copy; 6→2 ITU-R BS.775 fold-down
  /// (L' = L + 0.7071·C + 0.7071·Ls, R' = R + 0.7071·C + 0.7071·Rs, LFE dropped);
  /// otherwise copy min(src,dst) channels and zero-fill the rest.
  pub fn fit_channels(block: &AudioBlock, dst_channels: usize) -> AudioBlock;
  ```
  6-channel order is WAV/SMPTE: L, R, C, LFE, Ls, Rs. Add `// Phase 2: replaced by ChannelRouter` on `fit_channels`.
- **GOTCHA**: A full-scale sine has RMS −3.01 dBFS. The PRD's "−20 dBFS tone reads −20" is **peak** (peak_db −20, rms_db ≈ −23.01). The legacy `*_db_*` fields in `/stats/audio-levels` report **peak**. Document this. Fold-down can exceed 1.0 — the headroom limiter runs *before* fit, so the engine meters output *after* fit and the clip flag reflects it honestly.
- **VALIDATE**: Task 4 tests.

### Task 4: Core tests + binaural length fix
- **ACTION**: Create `crates/core/tests/decode_tests.rs`, `crates/core/tests/meter_tests.rs`; fix the `render.rs` binaural branch.
- **IMPLEMENT**:
  - Fixture helper in each test file: `fn write_sine_wav(path, sr, channels, frames, amp, freq)` via `hound::WavWriter` (`SampleFormat::Int`, 16 bit) plus an f32 variant; files in `tempfile::tempdir()`.
  - decode tests: info sr/channels/total_frames; reading 1024-frame blocks sums to written frames and last block is shorter; values match (±1/32768 for i16, 1e-6 for f32); seek 24 000 → first sample equals source[24 000]; seek past end → `Ok(None)`; text file → `Err`; 6-ch file decodes 6 channels.
  - meter tests: amp `10^(-20/20)` → peak −20 ± 0.5, rms −23.01 ± 0.5; silence → `DBFS_FLOOR`; sample 1.0 → clipped; `fit_channels` 6→2 of centre-only → 0.7071·C both sides; 2→6 zero-fills.
  - `render.rs`: capture `let frames = input.frame_len();` at the top of `render`; in the binaural branch `left.truncate(frames); right.truncate(frames);`. Add a unit test in `render.rs` `mod tests`: binaural enabled, 1024-frame input → `output.frame_len() == 1024`. Comment: tail dropped per block until overlap-add lands.
- **MIRROR**: TEST_STRUCTURE (core).
- **VALIDATE**: `cargo test -p audio-ninja --test decode_tests --test meter_tests && cargo test -p audio-ninja --lib render`

### Task 5: Daemon outputs (`audio_engine/output.rs`)
- **ACTION**: Create output backends fed by an `rtrb` ring of interleaved `f32`.
- **IMPLEMENT**:
  ```rust
  #[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
  pub enum OutputKind { Auto, Cpal, Null }

  #[derive(Default)]
  pub struct OutputStats { pub frames_played: AtomicU64, pub underruns: AtomicU64 }

  pub trait EngineOutput: Send {
      fn channels(&self) -> usize;
      fn sample_rate(&self) -> u32;
      fn start(&mut self) -> Result<(), String>;
      fn pause(&mut self);      // stop consuming; ring content kept
      fn name(&self) -> String; // "cpal: <device>" | "null"
  }
  /// Returns the output plus the device channel count the producer must write.
  pub fn open_output(kind: OutputKind, sample_rate: u32, stats: Arc<OutputStats>)
      -> Result<(Box<dyn EngineOutput>, rtrb::Producer<f32>), String>;
  ```
  - `open_output` decides the channel count first (cpal: device `default_output_config()?.channels()`; null: 2), creates `RingBuffer::<f32>::new(sample_rate as usize / 2 * channels)`, moves the `Consumer` into the backend, returns the `Producer`.
  - **CpalOutput** (`#[cfg(feature = "audio-backends")]`): default host/device; build stream at `SampleRate(sample_rate)` with the device channel count; on failure `Err(format!("device does not support {sample_rate} Hz: {e}; resampling is not available yet"))`. Callback: paused (`AtomicBool`) → zero-fill & return; else take `min(consumer.slots(), data.len())` rounded down to whole frames via `read_chunk`, copy, zero-fill remainder; short while running → `underruns += 1`; `frames_played += copied / channels`. **No locks, allocation or logging.** Hold the stream in a `SendStream` wrapper with the same `unsafe impl Send` rationale as `crates/core/src/output.rs:393-396`.
  - **NullOutput**: thread that, while running, consumes `elapsed * sample_rate` frames (tracked against an `Instant` to avoid sleep drift; wake every 10 ms); same stats semantics; stops when its `Arc<AtomicBool> alive` is cleared on `Drop`.
  - `Auto` → try cpal, else null (return the reason so the engine can `warn!` it). Without `audio-backends`: `Cpal` → `Err("built without audio-backends")`, `Auto` → null.
- **MIRROR**: `crates/core/src/output.rs:470-530` for stream setup only.
- **VALIDATE**: unit tests in output.rs: NullOutput consumes 0.2–0.4 s of frames in 300 ms; empty ring while running → `underruns > 0`; paused → `frames_played` unchanged.

### Task 6: Engine thread (`audio_engine/mod.rs`)
- **ACTION**: Create the engine with a command channel and a published snapshot.
- **IMPLEMENT**:
  ```rust
  type Reply<T> = std::sync::mpsc::SyncSender<Result<T, String>>;
  pub enum Command {
      Load(PathBuf, Reply<MediaInfo>),
      Play(Reply<()>),
      Pause, Stop, Seek(u64),
      SetProcessing(ProcessingConfig),
      Shutdown,
  }
  #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
  pub enum PlayState { #[default] Stopped, Playing, Paused }   // serializes "Stopped"/"Playing"/"Paused" = old format!("{:?}")

  #[derive(Clone, Debug, Default, Serialize)]
  pub struct EngineSnapshot {
      pub state: PlayState,
      pub file: Option<PathBuf>, pub media: Option<MediaInfo>,
      pub position: u64,                         // AUDIBLE frames = seek_base + frames_played
      pub input_levels: Vec<ChannelLevels>, pub output_levels: Vec<ChannelLevels>,
      pub clipped: bool, pub underruns: u64, pub output_name: Option<String>,
      pub processing: ProcessingConfig, pub last_error: Option<String>,
  }

  #[derive(Clone)]
  pub struct AudioEngineHandle { tx: Sender<Command>, snapshot: Arc<Mutex<EngineSnapshot>> }
  impl AudioEngineHandle {
      pub fn load(&self, p: PathBuf) -> Result<MediaInfo, String>;  // request/reply, recv_timeout(5 s)
      pub fn play(&self) -> Result<(), String>;                     // recv_timeout(5 s)
      pub fn pause(&self); pub fn stop(&self); pub fn seek(&self, frame: u64);
      pub fn set_processing(&self, cfg: ProcessingConfig);
      pub fn snapshot(&self) -> EngineSnapshot;                     // clone under a brief lock
  }
  pub struct AudioEngine { handle: AudioEngineHandle, thread: Option<JoinHandle<()>> }
  impl AudioEngine {
      pub fn spawn(kind: OutputKind) -> Self;   // std::thread::Builder::new().name("audio-ninja-engine")
      pub fn handle(&self) -> AudioEngineHandle;
  }
  impl Drop for AudioEngine { /* send Shutdown, join */ }
  ```
  Loop (`BLOCK_FRAMES = 1024`):
  1. Commands: `try_recv` loop when Playing; `recv_timeout(20 ms)` otherwise.
  2. `Load`: `FileDecoder::open`; `ReferenceRenderer::new(sr)` + `processing.apply(&mut renderer)`; drop old output, `open_output(kind, sr, stats)` with fresh `OutputStats`; state Stopped, position 0; reply info (or error, leaving the previous file loaded).
  3. `Play`: error if no file (`"no file loaded"`); `output.start()` (error → reply Err, `last_error`); state Playing. `Pause`: `output.pause()`; Paused. `Stop`: pause; `decoder.seek(0)`; reopen output (clears ring); seek_base 0; levels reset to floor; Stopped.
  4. `Seek(f)`: `decoder.seek(f)` → actual; reopen output (clears ring) and `start()` again if Playing; `seek_base = actual`.
  5. While Playing and `producer.slots() >= BLOCK_FRAMES * out_ch`: `read_block` → `measure_into(input_levels)` → `renderer.render(block, &opts)` → `fit_channels(out_ch)` → `measure_into(output_levels)` → interleave into a reused `Vec<f32>` → `producer.write_chunk_uninit(n)?.fill_from_iter(buf.drain(..))`. On EOF: mark `draining`; when `producer.slots() == capacity` (ring empty) → pause output, Stopped, position = total frames.
  6. Ring full → `sleep(5 ms)`.
  7. Publish the snapshot after each block / at most every 20 ms: `position = seek_base + stats.frames_played`, `underruns`, levels, `clipped = any channel clipped`.
  - `let opts = RenderOptions { target_loudness: None, ..Default::default() };` — **critical**: `Default` turns on StreamingMusic normalization (`render.rs:46-56`); with `None` the renderer only normalizes when the `/processing` loudness setter enabled its own normalizer.
- **MIRROR**: STATE_PATTERN; `tracing::{info, warn}` in the engine thread only.
- **GOTCHA**: Renderer and decoder are created and owned *inside* the thread (no Send bound needed on them). `AudioEngineHandle` is `Send + Sync + Clone` (Sender is Sync on ≥1.72). Async handlers call the blocking `load`/`play` via `tokio::task::spawn_blocking` with a cloned handle — never hold the `RwLock` write guard across that await.
- **VALIDATE**: unit tests in `mod.rs` (null output, hound WAV in tempdir): load → play → after 300 ms position within 0.2–0.4 s of frames; pause → position stable within one block over 100 ms; seek(24 000) → position ≥ 24 000 within 100 ms; 0.5 s file reaches Stopped within 1.5 s; −20 dBFS sine output peak −20 ± 0.5; play without load → Err.

### Task 7: Rewire `EngineState` and transport API
- **ACTION**: Update `engine.rs`, `lib.rs`, `api.rs`, `main.rs`.
- **IMPLEMENT**:
  - `EngineState` gains `audio: AudioEngine` + `pub fn audio(&self) -> AudioEngineHandle`. `EngineState::new()` → `EngineState::with_output(kind: OutputKind)`; keep `new()`/`Default` = `with_output(OutputKind::Null)` for back-compat. Remove `transport_state`, `playback`, `PlaybackState`, `TransportState`, `play/pause/stop/seek` (state now comes from the snapshot). Keep `transport_mode`, speakers, layout, calibration, I/O managers.
  - Delete `parse_wav_metadata`, `parse_flac_metadata`, `parse_audio_metadata` and the `std::fs::File` / `std::io::{Read, Seek, SeekFrom}` imports.
  - `lib.rs`: `impl AppState { pub fn new(kind: OutputKind) -> Self }`; `main.rs` uses it.
  - `main.rs` Args: `/// Audio output: auto (device if present, else null), cpal, or null` `#[arg(long, value_enum, default_value = "auto")] output: OutputKind`. Register `.route("/api/v1/processing", get(api::get_processing).post(api::set_processing))`.
  - api.rs (each handler: `let audio = state.engine.read().await.audio();` then drop the guard):
    - `transport_play` → `Result<StatusCode, (StatusCode, Json<ErrorResponse>)>`; via `spawn_blocking(move || audio.play())`; Err → **409** `{error}`.
    - `transport_pause` / `transport_stop` → 200.
    - `transport_status` → `{"state": snap.state}`.
    - `transport_seek` → 400 if `snap.file.is_none()`; else `audio.seek(position)`; 200.
    - `load_audio_file` → keep `exists()` check; `spawn_blocking(move || audio.load(path))`; 200 `{success, file, status:"loaded", sample_rate, channels, total_frames, codec}`; error → `warn!` + 400 `{error}`.
    - `playback_status` → `{mode, file, position, total_samples: total_frames.unwrap_or(0), sample_rate (48000 if none, as before), channels, transport_state, underruns, output}` — old keys kept.
    - `stats`, `stats_network` → `matches!(snap.state, PlayState::Playing)` instead of `transport_state`.
    - `stats_audio_levels` → **delete the jitter closure**; from snapshot:
      ```json
      { "input_db_left":  in[0].peak_db,  "input_db_right":  in[1 or 0].peak_db,
        "output_db_left": out[0].peak_db, "output_db_right": out[1 or 0].peak_db,
        "per_speaker_db": [out[i].peak_db ...],
        "channels": [{ "peak_db", "rms_db", "clipped" } ...],
        "clipping": snap.clipped, "source": "engine" }
      ```
      Nothing loaded / no levels yet → `-120.0` scalars, empty arrays, `clipping:false`.
    - Add `fn error_response(code: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<ErrorResponse>)`.
- **MIRROR**: HANDLER_PATTERN, ERROR_HANDLING.
- **GOTCHA**: `per_speaker_db` now means per *output channel* until Phase 2's router. Seek `position` remains **frames**. `stats_sync`'s `jitter_ms` field is unrelated and stays.
- **VALIDATE**: `cargo test -p audio-ninja-daemon`.

### Task 8: `/api/v1/processing`
- **ACTION**: Create `crates/daemon/src/processing.rs`; handlers in `api.rs`.
- **IMPLEMENT**:
  ```rust
  #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
  #[serde(rename_all = "snake_case")]
  pub enum LoudnessSetting { Television, StreamingMusic, FilmTheatrical, FilmHome, Custom { lufs: f32 } }
  #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
  #[serde(rename_all = "snake_case")]
  pub enum DrcSetting { Speech, Music, Cinema }
  #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
  #[serde(default)]
  pub struct ProcessingConfig {
      pub loudness: Option<LoudnessSetting>,  // default None
      pub drc: Option<DrcSetting>,            // default None
      pub headroom_db: f32,                   // default 3.0, valid 0.1..=20.0
      pub binaural: bool,                     // default false
  }
  impl Default for ProcessingConfig { ... }
  impl ProcessingConfig {
      pub fn validate(&self) -> Result<(), String>; // finite; headroom range; custom lufs in -40.0..=0.0
      pub fn apply(&self, r: &mut ReferenceRenderer);
  }
  ```
  `apply`: loudness → `set_loudness_target(LoudnessTarget::Television | StreamingMusic | FilmTheatrical | FilmHome | Custom(lufs))` / `disable_loudness_normalization()`; drc → `apply_drc_preset(DRCPreset::Speech|Music|Cinema)` / `disable_drc()`; `set_headroom_db(h)`; binaural → `enable_binaural(<default HeadphoneProfile>)` (check the variants in `crates/core/src/hrtf.rs` and use the neutral one; on `Err`, `warn!` and leave disabled) / `disable_binaural()`.
  Handlers: `GET` → `Json(snapshot.processing)`; `POST` (full or partial body; serde defaults fill the rest) → `validate` → 400 `{error}` or `audio.set_processing(cfg.clone())` → 200 `Json(cfg)`. The engine stores the config in the snapshot right away and re-applies it on every `Load`.
- **GOTCHA**: Binaural makes the render output 2-channel; `fit_channels` maps it to the device. Changing `headroom_db` recreates the limiter (gain state resets) — fine.
- **VALIDATE**: tests: GET default → `loudness: null`, `headroom_db: 3.0`; POST `{"drc":"music","headroom_db":6}` → 200 and GET reflects it; POST `{"headroom_db":50}` → 400; POST `{"loudness":{"custom":{"lufs":-16}}}` → 200.

### Task 9: Daemon tests
- **ACTION**: Edit `crates/daemon/tests/api_tests.rs`; create `crates/daemon/tests/engine_tests.rs`.
- **IMPLEMENT**:
  - `create_test_app()` → `let app_state = AppState::new(OutputKind::Null);`; register `/api/v1/processing` GET+POST.
  - Replace the hand-written header-only WAV fixtures (~lines 680-760) with `hound`-written files of ≥ 4800 frames; tighten `total_samples` to the exact count.
  - `test_transport_play` (nothing loaded) → expect **409**; add `test_transport_play_after_load` → 200.
  - `test_stats_audio_levels`: existing assertions still hold; add `assert_eq!(body["source"], "engine")`.
  - `engine_tests.rs` (`#[tokio::test(flavor = "multi_thread")]`, same router helper or `AppState::new(OutputKind::Null)` + a small router): load −20 dBFS 1 kHz stereo 2 s WAV → play → sleep 300 ms → `position` > 0 and < total; `output_db_left` −20 ± 0.5; seek 48 000 → position ≥ 48 000; pause holds position; short file → `transport_state == "Stopped"`; processing round-trip.
- **GOTCHA**: CI runs `--test-threads=1` on ubuntu + macOS — always `OutputKind::Null`, never cpal. Timing asserts use ranges.
- **VALIDATE**: `cargo test -p audio-ninja-daemon -- --test-threads=1`

### Task 10: Docs
- **ACTION**: Update `docs-site/src/api/reference.md`: load-file response, play 409, playback-status keys, audio-levels `channels[]` + peak semantics + −120 floor, new `/processing` schema, `--output` flag, ALSA headers to build on Linux. Add "Known limitations": default device only, no resampling, loudness gain-riding, DRC auto-makeup sign, binaural tail truncation. Add a PRD decisions-log row: "decoder lives in `decode.rs` (symphonia 0.5); `ffmpeg.rs` stubs kept for IAMF".
- **VALIDATE**: Every route in `main.rs` appears in the doc with matching method/path.

---

## Testing Strategy

### Unit Tests

| Test | Input | Expected Output | Edge Case? |
|---|---|---|---|
| decode_reads_all_frames | 48k stereo i16 WAV, 10 000 frames | Σ frames = 10 000, last block < 1024 | |
| decode_float_wav | f32 WAV | samples equal within 1e-6 | |
| decode_seek_accurate | seek 24 000 | first sample == source[24 000] | |
| decode_seek_past_end | seek 10⁹ | next read `Ok(None)` | yes |
| decode_not_audio | text file | `Err` | yes |
| decode_6ch | 6-ch WAV | `channels == 6` | |
| meter_minus20_peak | −20 dBFS sine | peak −20 ± 0.5, rms −23.0 ± 0.5 | |
| meter_silence | zeros | −120.0, not clipped | yes |
| meter_clip | sample 1.0 | clipped | yes |
| fit_6_to_2 | C-only | L = R = 0.7071·C | |
| fit_2_to_6 | stereo | ch 2..5 zero | |
| render_binaural_len | 1024 frames, binaural | 1024 frames out | yes |
| null_output_paces | 300 ms | 0.2–0.4 s of frames | |
| null_output_underrun | empty ring | underruns > 0 | yes |
| engine_play_advances | 1 s WAV | position in range after 300 ms | |
| engine_pause_holds | pause | position stable | |
| engine_eof_stops | 0.5 s WAV | Stopped | yes |
| engine_play_without_file | — | Err / HTTP 409 | yes |
| processing_validate | headroom 50 | HTTP 400 | yes |

### Edge Cases Checklist
- [x] Empty input (data-less WAV → load error with reason or 0 frames, no panic)
- [x] Unsupported file → 400 with reason
- [x] Seek beyond end / while stopped / with no file (400)
- [x] Load while playing (old output dropped, no double audio)
- [x] Concurrent API calls (serialized through the command channel)
- [x] No audio device (Auto → null, warned)
- [x] Device refuses sample rate → 409 with reason

---

## Validation Commands

### Static Analysis
```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude audio-ninja-gui --all-targets --all-features -- -D warnings
cargo build -p audio-ninja-daemon --no-default-features
```
EXPECT: zero warnings; builds with and without cpal.

### Unit + Integration Tests
```bash
cargo test -p audio-ninja --test decode_tests --test meter_tests
cargo test -p audio-ninja --lib
cargo test -p audio-ninja-daemon -- --test-threads=1
```
EXPECT: all pass.

### Full Test Suite (CI parity)
```bash
cargo test --workspace --exclude audio-ninja-gui --all-features --lib --test '*' -- --skip e2e_ --test-threads=1
cargo test --workspace --exclude audio-ninja-gui --all-features --doc
```
EXPECT: no regressions (`loudness_render_tests` unchanged — renderer defaults untouched).

### Simulation-removal check
```bash
grep -n "let jitter" crates/daemon/src/api.rs
grep -rn "parse_wav_metadata\|parse_flac_metadata" crates/daemon/src
```
EXPECT: no matches.

### Manual Validation
- [ ] `cargo run -p audio-ninja-daemon -- --output cpal -v`
- [ ] `curl -X POST localhost:8080/api/v1/transport/load-file -H 'content-type: application/json' -d '{"file_path":"/path/to/song.wav"}'` → info JSON
- [ ] `curl -X POST localhost:8080/api/v1/transport/play` → audible
- [ ] `watch -n0.5 curl -s localhost:8080/api/v1/transport/playback-status` → position advances
- [ ] seek to `sample_rate*30` → audio jumps to 0:30
- [ ] `sox -n -r 48000 -c 2 tone.wav synth 10 sine 1000 vol -20dB`, play, `curl …/stats/audio-levels` → `output_db_left` ≈ −20
- [ ] POST `/processing` `{"binaural":true}` → binaural on headphones
- [ ] `--output null` on a machine without audio → position still advances

---

## Acceptance Criteria
- [ ] A WAV file plays audibly on the default device
- [ ] Position advances in real time; seek works; EOF → Stopped
- [ ] −20 dBFS test tone reads −20 ± 0.5 dB (peak) on `/stats/audio-levels`
- [ ] Jitter simulation and hand-written metadata parsers deleted
- [ ] `/api/v1/processing` GET/POST drive the live renderer
- [ ] fmt, clippy, build (with/without `audio-backends`), tests pass; tests need no audio device

## Completion Checklist
- [ ] SPDX header + `//!` doc on every new file
- [ ] thiserror enums in core; `Result<_, String>` + tracing in daemon
- [ ] No lock, allocation or logging in the cpal callback
- [ ] `RenderOptions.target_loudness = None` in the engine
- [ ] Legacy JSON keys preserved for the GUI
- [ ] Docs updated incl. known limitations
- [ ] No Phase 2 scope (no SpeakerSink / router / selected device)

## Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Device rejects the file's sample rate (e.g. 44.1k on 48k-only HDMI) | M | M | Clear 409; resampler is a follow-up; PipeWire/Pulse/CoreAudio usually accept |
| symphonia 0.5 API details differ from snippets | M | L | Follow the 0.5 `symphonia-play` example on docs.rs; named types exist in 0.5 |
| Timing-based tests flaky on CI | M | M | Null output, wide windows, multi-thread runtime |
| Loudness normalizer pumps when enabled | H | L | Default off, documented, follow-up |
| `cpal::Stream` is !Send on some platforms | L | M | Same `SendStream` wrapper as `core/src/output.rs`; stream only touched on the engine thread |
| MSRV bump to 1.77 | L | L | Already effectively required by axum 0.8 / tauri 2 |

## Notes
- Position unit is **frames** everywhere (`position` / `total_samples` keep their names; `total_samples` already meant frames).
- The PRD said "replace the ffmpeg.rs stubs"; this plan adds `decode.rs` instead and keeps `ffmpeg.rs` for the IAMF pipeline, whose traits return `IamfStreamConfig` and have tests.
- Follow-ups to file: resampler (rubato), loudness gating/smoothing, DRC auto-makeup sign, binaural overlap-add, more codecs, selected-device output (Phase 2).
