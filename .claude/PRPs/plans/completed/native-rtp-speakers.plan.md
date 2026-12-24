# Plan: Native RTP sink and reference speaker client (PRD phase 6, part 1)

## Summary
A first-party network speaker path:
- The daemon streams one channel per speaker as RTP L16 with presentation times.
- A small `audio-ninja-speaker` program receives it, syncs its clock with the existing
  time-sync service, and plays each packet at its presentation time on a local output.
- Discovery: speakers find the daemon from a configured address in part 1; mDNS announce and
  browse come in part 2.

## Protocol (`audio_ninja::speaker_proto`, version 1)
**Control (UDP, speaker → daemon `--speaker-port`)**
- A 6-byte header: magic `ANSP`, version, kind; then JSON.
- `Hello {id, name, version}` is sent every second and doubles as keepalive.
- The daemon answers `Welcome {timesync_port, sample_rate}`.
- `Bye` on exit. A speaker silent for 5 s is forgotten.

**Media (UDP, daemon → the address the hellos come from)**
- RTP v2, payload type 96, L16 big-endian mono, 480 frames (10 ms at 48 kHz) per packet.
- One-byte header extension (0xBEDE), element id 1, 16 bytes:
  - presentation time of the first frame on the daemon clock (i64 ns)
  - sample rate (u32)
  - epoch (u16), incremented on every flush (seek, pause, stop): the speaker drops everything
    from the old epoch
  - reserved (u16)
- The RTP timestamp counts frames, so lost packets show up as gaps.

## Daemon side
- `sink/net.rs`: the `Schedule`/`Pacer` from the Snapcast sink, moved out so both network
  sinks share them. The pacer calls a flush hook.
- `sink/rtp.rs`: `RtpServer` (control socket, registry, `install`/`installed`) and
  `RtpSink` (`rtp:<speaker id>`, one channel; packetises in `write_timed`; lead 150 ms; a flush
  bumps the epoch). `list_sinks`, `probe` and `open` dispatch like Snapcast.
- Daemon flag `--speaker-port <PORT>`. It needs `--timesync-port`; the daemon refuses to start
  without it.

## Speaker side (`audio_ninja::speaker`)
- `SpeakerClient`: hello loop, time-sync loop (`TimeSyncClient`, `ClockEstimator`) and RTP
  receive.
- `Playout`:
  - Holds packets in order by RTP timestamp; fills gaps with silence once a gap's deadline
    nears; drops late packets.
  - Writes contiguous audio to a local `SpeakerSink`.
  - Starts the sink so the first frame is heard at its local time.
  - Corrects any error over 1 ms between when a frame is heard and when it is due by skipping
    or inserting frames (`align_frames`).
  - Reports sync error p95, packets lost or late, and underruns.
- Binary crate `crates/speaker` (`audio-ninja-speaker`) with `--server`, `--id`, `--name`,
  `--output`.

## Tests
- Protocol round trips (control, RTP with extension, rejection of bad input).
- Playout units: gap fill, late drop, epoch flush, reordering inside the window.
- Loopback, end to end, in one process: `RtpServer` + time-sync server on a clock offset by
  +3.7 s from the speakers' clock, two speakers with null outputs. Both play the same frames:
  the heard time of a frame matches its local pts within 2 ms p95, and the two speakers agree
  within 2 ms. Packet loss (dropping every 50th packet) is filled. A flush (new epoch) restarts
  playback.
- Daemon test: the speaker appears as `rtp:<id>` in `/sinks`; routing a channel to it streams
  packets.

## Not in part 1
Opus (needs libopus), mDNS, resampling-based drift correction (frame skip/insert for now), Pi
measurements.
