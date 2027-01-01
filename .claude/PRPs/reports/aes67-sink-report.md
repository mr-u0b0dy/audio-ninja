# Implementation Report: AES67 sink (PRD phase 9, stretch)

## Summary
Audio Ninja sends one AES67 stream: the multichannel sink `aes67` (1–8 channels, 48 or
96 kHz). It goes out as RTP L24 in 1 ms packets to a multicast group, is announced with
SAP/SDP, and is timed by a new software PTPv2 clock. That clock follows the best
grandmaster on the network, or leads when there is none. Everything is written from
public RFCs and public descriptions of the PTP message layouts; the paywalled AES67 and
IEEE 1588 texts were not used, nor was any GPL code. **It has not been tried with real
AES67 equipment.**

## What was built
- `crates/core/src/ptp.rs` (new):
  - Codec: the 34-byte header, Sync, Delay_Req, Follow_Up, Delay_Resp, Announce
    (44/44/44/54/64 bytes). `ClockIdentity` is an EUI-64, random and locally
    administered.
  - The BMCA dataset comparison.
  - `PtpClock`:
    - Modes `Auto` (default), `Lead` and `Follow`.
    - Lead: two-step Sync and Follow_Up 8 times a second, Announce every second,
      Delay_Resp. Its time is TAI (system time + 37 s), fixed onto the daemon clock.
    - Follow: a Delay_Req after each Sync. Each Delay_Req leg is paired with the next
      Sync leg and fed into the existing `ClockEstimator`.
    - Auto: leads after 3 quiet announce intervals, follows a better master, and leads
      again when that master goes quiet. When it switches from following to leading it
      carries on from the followed time.
  - An epoch counter that changes whenever the timescale can jump.
  - Configurable sockets (319/320 and 224.0.1.129 by default). Binding without
    privileges gives a clear error.
  - `stop()`: the running task holds the clock, so `Drop` alone could not stop it.
- `crates/core/src/sink/aes67.rs` (new):
  - SDP per RFC 4566 and 7273: `ts-refclk` with the grandmaster, `mediaclk:direct=0`,
    `ptime:1`, `clock-domain`.
  - SAP per RFC 2974: announce at once, on every SDP change (with a new version and
    message id), and every 30 s; `withdraw()` sends the deletion.
  - `Aes67Sink`:
    - The stamp is `T = ptp(pts) − latency`. A dedicated thread sends each packet at
      about `pts − latency − 0.5 ms`, because receivers buffer only their link offset.
    - Contiguous RTP timestamps. A one-sample skip or repeat corrects daemon/PTP drift;
      it re-anchors (with the marker bit) after more than 10 ms of error, a flush, a gap
      or a PTP epoch change.
    - Nothing is sent without PTP time; the sink then says "waiting for PTP time".
    - 44.1 kHz is refused with a clear reason.
- `sink/mod.rs`:
  - `SinkKind::Aes67`, listing, probe and open for the `aes67` id.
  - Open is refused when the stream is off, with a `--aes67-dest` hint, and when the
    routes need more channels than the stream has.
- Daemon:
  - Flags `--aes67-dest`, `--aes67-channels`, `--aes67-name`, `--aes67-source`,
    `--aes67-latency-ms`, `--aes67-ptp`, `--aes67-ptp-domain`, `--aes67-ttl`, `--no-sap`.
  - Ctrl-C withdraws the SAP announcement before exiting; this handler is installed only
    when SAP is on.
- OpenAPI `kind` enum; `guide/aes67.md` (sidebar); configuration flags; API reference.
- New dependency: `socket2 = "0.6"` (already in the lock file) for address reuse and
  multicast options.

## Validation
| Check | Result |
|---|---|
| `cargo fmt --check` | pass |
| clippy, all features | clean |
| clippy, no default features | clean |
| CI test command | **469 passed, 0 failed** |
| bin tests (cli 7, speaker 3) | pass |
| docs build | pass (36 pages) |
| `ptp` unit tests (4) | pass |
| `ptp_tests` (3), 3 runs | pass; follower within **0.024 ms** of the leader despite a +3.7 s offset and 50 ppm drift |
| `aes67` unit tests (2) | pass |
| `aes67_tests` (4), 8+ runs | pass; under 300 ppm drift: 14–15 frames skipped, as expected, stamps within 1–3 samples |
| `aes67_routing_tests` (1), 3 runs | pass; left channel peak 0.5 exactly, right channel 0 |
| Daemon without privileges | exits with "binding UDP port 319 needs privileges (root, or CAP_NET_BIND_SERVICE)" |
| Daemon in an unprivileged user+network namespace (`unshare -rn`, loopback only) | PTP starts, leads after 3 s; `aes67` listed with 4 channels; nothing reached the LAN |

## Deviations from plan
- Sending is paced by a dedicated thread, rather than packets going out when written,
  so receivers with small buffers are not flooded.
- Added drift handling by sample slip (it was not in the plan), after working out that
  following a grandmaster otherwise lets stamps drift by about 3 ms a minute at 50 ppm.
- `--no-sap` is its own flag; `--no-mdns` is unchanged.

## Not done / known gaps
- Never run with real AES67 receivers or a real grandmaster.
- Software timestamps only (tens of µs). No hardware timestamping, peer-to-peer delay,
  transparent clocks, management messages, IPv6, or unicast negotiation.
- One stream; no receiving; no NMOS discovery. (RAVENNA's mDNS and RTSP came with C5.)
- The stream flows only while playing, so receivers lose lock between tracks.
- Needs root or `CAP_NET_BIND_SERVICE` for ports 319/320, and conflicts with `ptp4l`
  on the same host.
- The TAI–UTC offset is fixed at 37 s; no leap second handling.

## Addendum: status endpoint and CLI (2026-12-24)
- `GET /api/v1/aes67`: stream settings, `in_use`, live `PtpStatus` and the current
  SDP, or `{"enabled": false}`. Documented in openapi.yaml and the API reference.
  Tested in `api_tests.rs` (off) and `aes67_routing_tests.rs` (on).
- `audio-ninja aes67 [--json | --sdp]`. Smoke-tested against the real daemon on
  loopback (off) and inside `unshare -rn` with `--aes67-source 127.0.0.1` (on: leading,
  SDP printed).
- Files at rates other than 48 / 96 kHz are now resampled to 48 kHz instead of being
  refused (see the realtime-engine-core report).
