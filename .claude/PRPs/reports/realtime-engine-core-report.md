# Implementation Report: Real-time Engine Core (PRD Phase 1)

## Summary
The daemon now plays audio. A dedicated engine thread decodes WAV/FLAC with symphonia. Each block is metered on input, run through `ReferenceRenderer`, fitted to the output's channel count and metered again on output. It then goes through a lock-free rtrb ring to either the default cpal device or a real-time-paced null output.

Transport endpoints are now commands to that thread:
- play, pause and stop control playback; Play after the end restarts from the top
- seek is sample-accurate
- position counts frames the output has actually consumed

`/stats/audio-levels` serves real per-channel peak and RMS levels; the simulation is deleted. `/api/v1/processing` (GET/POST) drives loudness, DRC, headroom and binaural on the live renderer. The daemon gained a `--output auto|cpal|null` flag.

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Large | Large |
| Confidence | 7/10 | Single pass, with two engine bugs found by tests and one performance bug found by debugging |
| Files Changed | 18 | 21 (8 created, 13 updated) |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | Dependencies and MSRV | Complete | Deviated: the daemon also needs `cpal` as an optional dependency |
| 2 | `core::decode` FileDecoder | Complete | |
| 3 | `core::meter` | Complete | |
| 4 | Core tests + binaural length fix | Complete | Uses `resize` instead of `truncate`, so short output is zero-padded |
| 5 | Daemon outputs | Complete | Deviated: flush-in-callback instead of reopening the device |
| 6 | Engine thread | Complete | Deviated: about 100 ms queue target; Play after the end restarts |
| 7 | Rewire EngineState + transport API | Complete | |
| 8 | `/api/v1/processing` | Complete | |
| 9 | Daemon tests | Complete | Header-only WAV fixtures kept (symphonia accepts them) |
| 10 | Docs | Complete | Also updated `crates/daemon/openapi.yaml` |
| — | Limiter performance fix | Complete | Unplanned; see Issues |

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Static Analysis | Pass | `cargo fmt --check`; clippy `-D warnings` with `--all-features` and with daemon `--no-default-features` |
| Unit Tests | Pass | 325 workspace tests, 0 failed; daemon suite passed 5 runs in a row |
| Build | Pass | With and without `audio-backends`; examples build |
| Integration | Pass | Live daemon on the null output, driven with curl (see below) |
| Edge Cases | Pass | Covered by tests and the live run |

Live run on the null output:
- load reported 48 kHz, 2 ch, `pcm_s16le`, 144 000 frames
- position advanced
- output meters read −20.00 dBFS for a −20 dBFS tone
- seek moved to the requested position
- toggling binaural mid-play caused 0 underruns
- playback stopped at exactly 144 000 frames

Live run on cpal: the real default device opened for both 48 kHz and 44.1 kHz files. Play was not pressed, so no sound was produced; audible playback still needs a manual check.

## Files Changed

| File | Action | Lines |
|---|---|---|
| `Cargo.toml` | UPDATED | +6 / −1 |
| `crates/core/Cargo.toml` | UPDATED | +3 |
| `crates/core/src/lib.rs` | UPDATED | +2 |
| `crates/core/src/decode.rs` | CREATED | +275 |
| `crates/core/src/meter.rs` | CREATED | +119 |
| `crates/core/src/loudness.rs` | UPDATED | +72 / −7 |
| `crates/core/src/render.rs` | UPDATED | +26 / −1 |
| `crates/core/tests/decode_tests.rs` | CREATED | +177 |
| `crates/core/tests/meter_tests.rs` | CREATED | +87 |
| `crates/daemon/Cargo.toml` | UPDATED | +7 |
| `crates/daemon/src/audio_engine/mod.rs` | CREATED | +685 |
| `crates/daemon/src/audio_engine/output.rs` | CREATED | +337 |
| `crates/daemon/src/processing.rs` | CREATED | +166 |
| `crates/daemon/src/engine.rs` | UPDATED | +30 / −182 |
| `crates/daemon/src/api.rs` | UPDATED | +110 / −80 |
| `crates/daemon/src/lib.rs` | UPDATED | +13 |
| `crates/daemon/src/main.rs` | UPDATED | +15 / −10 |
| `crates/daemon/tests/api_tests.rs` | UPDATED | +136 / −14 |
| `crates/daemon/tests/engine_tests.rs` | CREATED | +207 |
| `crates/daemon/openapi.yaml` | UPDATED | +146 / −10 |
| `docs-site/src/api/reference.md` | UPDATED | +159 / −5 |

## Deviations from Plan
1. **The daemon depends on `cpal` directly.** WHAT: the `audio-backends` feature now forwards to both `audio-ninja/audio-backends` and `dep:cpal`. WHY: the daemon's own output code calls cpal, and the core crate doesn't re-export it.
2. **Flush in the callback instead of reopening the device.** WHAT: seek and stop set a `flush` flag; the consumer drains the ring and clears the flag. The cpal stream runs continuously, and a `running` flag decides whether audio is consumed. WHY: reopening a device on every seek is slow and can click. The device is still reopened as a fallback if the flush times out (500 ms).
3. **About 100 ms queue target.** WHAT: the engine keeps roughly 100 ms queued (at least 2 blocks), not the full 500 ms ring. WHY: meters and seek then lag what you hear by about 100 ms instead of 500 ms.
4. **Output held during seek.** WHAT: consumption pauses while the ring is flushed and refilled, then resumes. WHY: otherwise the refill gap played as silence and counted as an underrun (found in the live run).
5. **Play after the end restarts** from the top, which the plan didn't specify.
6. **`EngineState::load_audio_file` takes `&self` and returns `MediaInfo`.** A free function `engine::load_audio_file(&AudioEngineHandle, …)` is what the async handler calls inside `spawn_blocking`.
7. **Header-only WAV fixtures kept.** The plan said to replace them, but symphonia accepts data-less WAVs, so they still pass. New tests use hound-generated audio.
8. **`/stats/audio-levels` gained an `input_channels` array** alongside `channels`.

## Issues Encountered
1. **Stop played audio from the top.** Stop rewound before halting the output, so a few frames from the start played and position wasn't 0. Fixed by halting first; caught by `test_stop_rewinds`.
2. **The limiter was O(n × lookahead).** `HeadroomManager::apply_limiting`, which is always on, rescanned the 144-sample window for every sample. In debug builds that cost about 14 ms per 1024-frame block, against a 21 ms real-time budget, so seeks stalled about 250 ms. It is now a sliding-window maximum (O(n)):
   - debug: 14 ms → 0.7 ms per block
   - release: 0.61 ms → 0.09 ms per block
   - `test_sliding_window_limiter_matches_reference` proves the output is bit-identical to the old algorithm
3. **I deleted `crates/core/examples/` by mistake** while removing a temporary benchmark (the folder already existed). I restored the four tracked files from git right away; they are unchanged and build.

## Tests Written

| Test File | Tests | Coverage |
|---|---|---|
| `crates/core/tests/decode_tests.rs` | 9 | info, full read, i16/f32 values, accurate seek, seek past end, bad/missing files, 6 channels |
| `crates/core/tests/meter_tests.rs` | 7 | −20 dBFS peak/RMS, silence floor, clip flag, dBFS conversion, 6→2 fold-down, 2→6, identity |
| `crates/core/src/render.rs` (unit) | 1 | binaural keeps block length |
| `crates/core/src/loudness.rs` (unit) | 1 | sliding-window limiter equals the reference |
| `crates/daemon/src/audio_engine/output.rs` (unit) | 4 | null pacing, underruns, paused consumes nothing, flush |
| `crates/daemon/src/audio_engine/mod.rs` (unit) | 6 | play without file, play+meters, pause/seek, end of stream + restart, stop rewinds, bad load keeps previous |
| `crates/daemon/src/processing.rs` (unit) | 4 | defaults, validation, JSON shape, binaural toggle |
| `crates/daemon/tests/api_tests.rs` | +5 (41 total) | play 409/200, processing GET/POST/validation, levels source and floor, unsupported format → 400 |
| `crates/daemon/tests/engine_tests.rs` | 5 | HTTP end-to-end: media info, position + −20 dB meters, seek/pause/stop with no underrun, play to end, seek without file |

## Behaviour Changes for API Clients
- `POST /transport/play` returns **409** `{error}` when no file is loaded; it used to always return 200.
- `POST /transport/load-file` returns **400** `{error}` for unsupported files. Junk files used to be "loaded" with guessed metadata.
- `per_speaker_db` now has one entry per *output channel* until the Phase 2 router.
- The GUI reads the same keys and state strings, so it stays compatible.

## Next Steps
- [ ] Manual check by ear: `cargo run -p audio-ninja-daemon -- --output cpal`, load a file, play, seek
- [ ] Code review via `/code-review`
- [ ] Commit / open a PR via `/prp-commit` and `/prp-pr` (nothing is committed yet)
- [ ] Follow-ups: resampler, loudness gating/smoothing, DRC make-up sign, binaural overlap-add, more codecs

## Addendum: resampling (gap-fill after phase 9, 2026-12-24)
- New `crates/core/src/resample.rs`:
  - Aligned (zero-delay) band-limited interpolation: a Kaiser-windowed sinc, β 9,
    32 zero crossings, cutoff 0.95 of the lower Nyquist.
  - A weight row per fractional position for ratios with ≤ 4096 positions (every
    common pair); table interpolation otherwise.
  - `tests/resample_tests.rs`:
    - Error against analytic tones is −100 to −117 dB across six rate pairs.
    - A 30 kHz tone is at −117 dB after 96 → 48 kHz.
    - Output does not depend on block size; the output length is exact.
  - Speed for 1 s of stereo 44.1 → 48 kHz: 13.7 ms in release, about 0.5 s in debug.
    The first version took 90 ms / 977 ms. That debug speed starved the engine and
    made the daemon test fail; the cause was found with a fill trace.
- Engine (`audio_engine/mod.rs`):
  - Outputs open at the file's rate, else at the first of 48 / 44.1 / 96 kHz that
    every routed sink accepts (`ensure_outputs_at`). The null-sink fallback is tried
    only after every rate fails.
  - The session resamples decoded audio before rendering. The renderer runs at the
    output rate. Positions stay in file frames (`Session::position` scales by the
    ratio). The tail is flushed at end of stream.
  - Seek resets the resampler. Play and reconfigure keep a rate that is already open.
- Sendspin sinks now refuse rates other than 44.1 / 48 kHz, and rates a connected
  player lists no format at (`check_rate`), so the fallback can find one.
- Test: `daemon/tests/aes67_routing_tests.rs` plays a 44.1 kHz file through the
  48 kHz-only AES67 stream. It checks 48 kHz packets, 1 kHz (599 crossings in
  300 ms), level, and position in file frames.
- Still open: drift correction needs a varying ratio, which this resampler does not
  support yet.

## Addendum: CI (2026-12-24)
- `ci.yml`'s test step piped into `cargo2junit … || true`, so test failures never
  failed CI. `cargo2junit` also needs libtest JSON (nightly `-Z unstable-options`),
  so the XML was likely empty.
- The step now runs `cargo test` under `shell: bash` (pipefail), tees a log that is
  uploaded as the artifact, and runs the bin unit tests too.
- Not tried on a CI runner. macOS tests were never gating before, so the first runs
  may surface macOS-only failures.

## Addendum: processing fixes (2026-12-24)
- **DRC:**
  - Auto make-up was `threshold·(ratio−1)/ratio`, which is negative (−15 dB for
    −20 dB at 4:1). It is now `DynamicRangeControl::auto_makeup_db = −threshold·(1−1/ratio)`
    (+15 dB): full-scale peaks stay ≤ 0 dBFS and quiet audio is lifted.
  - Detection ran channel after channel on one envelope. It is now linked per frame,
    with the same gain on every channel.
  - Tests in `drc_tests.rs`. The `processing/drc.md` page documented a nonexistent
    `audio-ninja drc` command; it was rewritten around `processing set --drc`, with the
    real preset values.
- **Binaural was a silent no-op:** `enable_binaural` built an empty `HrtfDatabase`, so
  `render` failed every block and the input passed through. Even if loaded, the "KEMAR"
  data was synthetic: an impulse plus a 750 Hz sine, a cos(az) level difference, and an
  ITD wrapping through `usize`. It also mixed to mono at one position.
  - Replaced by `hrtf::SphericalHeadVirtualizer`, Brown & Duda's structural model:
    Woodworth ITD with fractional delay, plus a one-pole head shadow per ear (bilinear
    transform). Each channel plays from its virtual speaker (layouts by channel count),
    the LFE at −6 dB, and state persists across blocks.
  - The limiter now runs after the binaural mix.
  - Tests check the ITD (12–14 samples at 30°), the 8 kHz level difference (> 10 dB),
    the 100 Hz difference (< 1 dB), block-size independence, LFE centring and rotation.
  - `spatial/hrtf.md` rewritten honestly: no pinna or room model, no measured data,
    headphone profiles not applied.
- **Start timing:** `start_output` prefilled until the queue target. When filling ran
  near real time (resampling in a debug build), the prefill outlasted the 50 ms lead.
  The start became late, with the first ~150 ms counted as played, and the AES67
  position test flaked.
  - The prefill now stops 5 ms before the start (`fill_until(deadline)`); the run loop
    keeps filling afterwards.
  - Measured: play blocks for about one lead (55 ms, was 135–250 ms), and the position
    matches the time received (380 ms against 384 ms).

## Addendum: loudness (2026-12-24)
- **The old normalizer was an AGC:** per ~21 ms block, gain = target − that block's
  unweighted RMS level, unbounded. Fades and near-silence were pushed to target, all
  dynamics flattened, and it pumped.
- **Now BS.1770-4:**
  - `KWeighting`: shelf + RLB high-pass designed per rate. It matches the standard's
    48 kHz coefficients within 1e-6, and the −3.01 LUFS calibration holds at 48 and
    44.1 kHz.
  - `GatedLoudness`: 400 ms blocks every 100 ms, channel weights (surrounds 1.41,
    LFE 0), absolute and relative gates. A constant-memory histogram in 0.1 LU bins.
  - `LoudnessNormalizer`: drives the gain from the running integrated loudness. τ is
    0.5 s for the first 3 s of gated audio, then 5 s. Gain is clamped to −24 / +12 dB,
    ramped per block, and silence does not move it.
- `render()` with `opts.target_loudness` built a new normalizer every block; it is now
  kept.
- New `audio-ninja loudness FILE [--target] [--json]`, offline: integrated, loudest
  400 ms, sample peak and gain to target. `processing/loudness.md` had documented
  nonexistent `loudness`/`normalize` commands; it was rewritten.
- Tests in `loudness_render_tests.rs`: coefficients, calibration, gating, convergence
  to −14 LUFS, no pumping (gain swing < 1 dB, 20 dB section contrast kept), boost
  limit, silence. Plus a CLI unit test on a calibration WAV (−3.0 LUFS).

## Addendum: engine drift following (2026-12-24)
- Before, each sink was aligned to the timeline once per run. After that, a local
  device's crystal drifted against the system-clock timeline that the network sinks
  follow, at 50 ppm about 180 ms an hour between rooms. A slower non-master device
  filled its ring and dropped whole blocks (overruns).
- `Outputs::align` (called with every publish) now also checks each aligned sink every
  100 ms. It keeps a smoothed error (weight 0.2) and slips 1–4 frames past 0.3 ms
  through `align_frames`. Skips drop a frame; holds of up to 4 frames repeat the next
  frame (`sink::consume_into`). Timeline-paced network sinks ignore `align_frames`.
- `SinkStatus.slipped_frames` is in `GET /sinks` (`active[]`), documented
  in `openapi.yaml` and `reference.md`. The known limitation was reworded: this is
  slipping, not varying-ratio resampling.
- Test `test_outputs_follow_a_drifting_device`: a fake device 100 ppm slow over 60 s.
  288 frames of drift are taken out by slips, and the error never exceeds 0.5 ms once
  settled. Not measured on real hardware.

## Addendum: live input (2026-12-24)
- **The gap:** `POST /input/select` only recorded a choice, and nothing fed captured
  audio to the engine. This covers the PRD's "system-audio source" Could item,
  portably: capture from any cpal input, including PipeWire/Pulse monitors, Stereo Mix
  or BlackHole.
- **`crates/core/src/live.rs` (new):**
  - `channel()` → `LiveWriter` (the capture callback; maps channels, counts overruns)
    and `LiveInput`, joined by a lock-free rtrb ring of 2 s.
  - `read_block(frames, downstream)` primes to the target and drops the oldest excess.
    The latency it keeps (backlog plus the frames queued at the outputs) is smoothed;
    past ±target/2 it drops or repeats one frame per block, at most about 2000 ppm.
  - Running dry is an underflow only when the outputs are empty too.
  - `reset()` re-primes without emptying, so playback restarts with the newest audio.
- **`input::open_live_input(device, rate, target_ms)`:** cpal capture of up to 8
  channels (stereo preferred; f32, i16 or u16), reusing the recorder's `find_device`.
- **Engine:**
  - `Session.source` is a `Source` enum (`File` or `Live`), and `Read` adds `Wait`.
  - The fill loop passes the output queue, converted to source frames.
  - Seek (internal) re-primes; an external seek is refused for live input.
  - Play resets and waits up to 500 ms for priming. Without that, the outputs started
    empty and underran.
  - `EngineSnapshot.live` reports the device and `LiveStats`.
- **API and CLI:** `POST /transport/load-input {device?, sample_rate?}` falls back to
  the `/input/select` choice, then the default input, at 48 then 44.1 kHz.
  `playback-status` gained `live`; CLI `transport load-input [--device] [--rate]`.
  Documented in openapi, reference (with a known limitation) and cli-tui.
- **Tests:**
  - 8 `live::tests`: order, channel map, start latency, underflow, overflow,
    ±1000 ppm, and an eager reader with 0 slips and 0 underflows.
  - `test_live_input_plays_through_the_engine`: a fake real-time capture, tone at the
    output, position advancing, 0 underruns, seek refused, stop/play.
  - An API test for an unknown device.
- **Found while testing:**
  - The first version un-primed whenever the input ran dry, and controlled only the
    input backlog. Since the engine reads eagerly, that meant constant re-priming and
    starved outputs.
  - Fixed by controlling total latency and counting an underflow only when the outputs
    are empty.
- **Not tested with real capture hardware:** that would mean recording from the
  machine, which wasn't done unprompted.
- **Follow-up fixes:**
  - The held latency is now learnt during the first second after start (fast
    smoothing, no slips) and then held. Before, it was compared with the bare 30 ms
    target, so a network sink's lead (300+ ms queued at the outputs) or the start lead
    would have caused a dropped frame every block. Test:
    `test_fixed_output_delay_is_not_drift`.
  - Engine drift following skips timeline-paced sinks (lead > 0). They ignore
    `align_frames`, so slips counted for them would have been fiction.
  - GUI: a "Play this input" button in Sources → Input, and the transport bar shows
    "Live: <device>". Checked in a browser without a daemon (layout only).

## Addendum: channel fitting, transport status (2026-12-24)
- **Bug:** `meter::fit_channels` copied by position except for 5.1 → stereo. A mono file
  played only on the left speaker, and 7.1 or quad on stereo lost centre and surrounds.
  It is now a mixing matrix:
  - mono → front left and right
  - quad, 5.1 or 7.1 → stereo per BS.775 (LFE dropped), and → mono as that average
  - 7.1 → 5.1 (side and back surrounds at −3 dB each)
  - anything else copies by position as before
  It is used by both auto routing and manual routing by position. Five tests in
  `meter_tests.rs`.
- `GET /transport/status` now also carries `file` and `live`. The transport mode
  follows what is loaded (load-file → FilePlayback, load-input → LiveStream). The GUI
  mode help no longer promises that mixing file and live works (it's still a stored
  no-op).
- New `guide/live-input.md` (sidebar), covering monitor and loopback devices per OS,
  latency and limits.
- **End to end:** `speaker_routing_tests` gained a live phase: a fake capture routed to
  a null sink and an Audio Ninja network speaker. After warm-up, the speaker stays
  within 2 ms, with no lost frames, no underflows and ≤ 5 slips in 1.5 s. With the old
  fixed-target control the same test fails: 70 slips in 1.5 s.
- The ring's frame repeat is guarded for devices with more than 64 channels; its copy
  buffer would have panicked.

## Addendum: volume (2026-12-24)
- **There was no playback volume.** `ProcessingConfig.volume_db` (−80…0, −80 silent,
  serde default 0 so older settings files load) is applied by the engine after the
  renderer, ramped linearly across each block (`apply_volume`). The limiter and the
  loudness measurement never see it, and the test tone and calibration bypass it (they
  are emitted on a separate path).
- It is persisted with the processing settings. Exposed as CLI `processing set --volume`
  and a GUI Volume stage. GUI reset keeps the volume, so a reset never gets louder.
- Docs: reference (and the processing order, which was stale: binaural now comes
  before the limiter), openapi, configuration and cli-tui.
- Tests: ramp, engine playback 20 dB lower at −20 dB, range validation, old-file
  default.
- CLI `audio-ninja volume [DB|mute]` (parse test). Smoke-tested against a loopback
  daemon (`--no-config --output null`): show, −12, mute, a refused +5, `processing
  show`, `transport status` with file/live, and load-input with an unknown device
  (400). GUI processing chain: five stages in engine order (binaural before headroom,
  then volume), checked in a browser.
- Fix: the volume ramp started from full volume, so a stored volume (or one set while
  stopped) let the first block play loud. Volume set while not playing now applies
  at once. Regression test reads the first written samples through the output tap
  (verified failing without the fix: 0.49 vs ≤0.005).
- macOS: cross-checked libs and bins with `cargo check --target x86_64-apple-darwin
  --no-default-features` (tests and benches can't cross-build here: criterion's
  `alloca` C build script). Clean after gating `num_cpus` to Linux.
