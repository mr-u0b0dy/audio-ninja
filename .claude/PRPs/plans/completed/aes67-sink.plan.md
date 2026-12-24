# Plan: AES67 sink (PRD phase 9, stretch)

## Summary
Send one multichannel AES67 stream (RTP multicast, L24, 1 ms packets) that pro-audio
receivers can subscribe to. Announce it with SAP/SDP, and time it with PTPv2 (IEEE 1588)
on the daemon's own software PTP clock. That clock leads when no better grandmaster
exists and follows one that does.

## User Story
As someone with AES67 gear (Dante devices in AES67 mode, RAVENNA/Livewire receivers,
software receivers), I want Audio Ninja to appear as an AES67 source, so that speakers
on that gear play part of my layout in time with the rest.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: 9, AES67 sink (stretch)
- **Estimated Files**: about 12

## Sources (public only; the AES67 and IEEE 1588 texts are paywalled and not used)
- RTP: RFC 3550. L24/L16 payload: RFC 3190 / RFC 3551 (network byte order, interleaved).
- SDP: RFC 4566. Clock signalling: RFC 7273 (`a=ts-refclk:ptp=IEEE1588-2008:<gmid>:<domain>`,
  `a=mediaclk:direct=<offset>`). `a=ptime` and `a=clock-domain` as commonly published.
- SAP: RFC 2974 (UDP 9875; 239.255.255.255 for administratively scoped IPv4 sessions;
  header V=1, A, R, T, E, C, auth length, message id hash, origin source, payload type
  `application/sdp`).
- PTPv2 message layouts as publicly documented (34-byte common header; Sync, Delay_Req,
  Follow_Up, Delay_Resp, Announce; UDP 319 event / 320 general; IPv4 group 224.0.1.129).
  No GPL code (linuxptp, etc.) is read or copied.

## Design
- `crates/core/src/ptp.rs`:
  - Codec: `Header`, `Timestamp` (48-bit seconds + 32-bit ns), `ClockIdentity` (EUI-64
    from random bytes with FF-FE in the middle), `Message` enum.
  - `AnnounceData` and `better_master()`: the BMCA dataset comparison (priority1, class,
    accuracy, variance, priority2, identity).
  - `PtpClock` service:
    - Modes `Auto | Lead | Follow`.
    - Lead: Announce every 1 s, two-step Sync and Follow_Up 8 times a second, Delay_Resp
      to Delay_Req.
    - Follow: Delay_Req after each Sync; samples go to the existing `ClockEstimator`
      (the Delay_Req leg, then the next Sync leg, so `t4 >= t1`).
    - Auto: lead unless a better master announces, follow it while its announces
      continue, and take over again 3 announce intervals after they stop.
    - Time: lead = TAI (system time + 37 s) mapped once onto the engine clock; follow =
      estimator `to_remote`.
    - `ptp_ns(engine_ns) -> Option<i64>`, `grandmaster()`, `status()`.
  - Configurable socket addresses: defaults are 319/320 multicast; tests use loopback
    unicast. Binding 319/320 needs privileges, and the error says so.
- `crates/core/src/sink/aes67.rs`:
  - `Aes67Config{dest, source_ip, channels 1–8, name, ttl, payload_type 96}`, plus the
    SAP destination.
  - `Aes67Stream` is installed in a `OnceLock`. It is a single sink, `aes67`, with N
    discrete channels at 48 or 96 kHz.
  - SDP builder; SAP announce every 30 s; deletion when the sink closes and when the
    stream drops.
  - `Aes67Sink` (`PacedOutput`):
    - Packets of 1 ms (48 or 96 frames), L24 big-endian interleaved.
    - The RTP timestamp is `ptp_ns(pts) * rate / 1e9` mod 2^32 (`mediaclk:direct=0`),
      anchored at the start of a run and then counted in frames; it re-anchors after a
      flush or a gap.
    - Nothing is sent while PTP is unsynced; the sink names the problem.
- `sink/mod.rs`: `SinkKind::Aes67`, list, probe and open, and the `aes67` id.
- Daemon flags:
  - `--aes67-dest ADDR:PORT` (enables the stream)
  - `--aes67-channels` (default 2)
  - `--aes67-name`
  - `--aes67-source IP` (interface address: multicast out, SAP origin, SDP)
  - `--aes67-ptp auto|lead|follow` (default auto)
  - `--aes67-ptp-domain` (default 0)
  - `--aes67-ttl`

## NOT Building
- Receiving AES67, multiple streams, RAVENNA RTSP/mDNS session discovery, NMOS.
- PTP hardware timestamping, peer-to-peer delay, transparent clocks, management
  messages, IPv6, unicast negotiation.
- Packet times other than 1 ms; 44.1 kHz; L16 output.

## Tasks
1. `ptp.rs` codec and BMCA, with unit tests (round trips, layout sizes 44/44/44/54/64,
   comparison order).
2. `PtpClock` lead/follow/auto over sockets. Tests: loopback leader plus follower on a
   `SkewedClock`, agreeing within 1 ms; auto yields to a better master.
3. `sink/aes67.rs`: SDP, SAP, sink. Tests: RTP on loopback (1 ms packets, L24 values,
   contiguous timestamps equal to the PTP mapping); SAP and SDP fields; deletion on drop.
4. Dispatch, daemon flags, OpenAPI enum.
5. Docs `guide/aes67.md`, configuration, API reference.
6. Validate (CI parity), report, archive, PRD row 9.

## Validation
The same CI-parity commands as the earlier phases: fmt check, clippy (all features and
no default features), the workspace test command, bin tests, docs build.

## Risks
| Risk | Mitigation |
|---|---|
| Software timestamps give tens of µs of jitter | Documented; receivers buffer (AES67 link offsets ≥ 1 ms) |
| Ports 319/320 need privileges or clash with ptp4l | Clear error; even `--aes67-ptp follow` with an existing GM needs 319; documented |
| Untested with real receivers | Report and docs say so |
