---
title: Sync
---

Audio Ninja keeps track of when every block of audio should be heard, and lets you check
how close the speakers really are.

## How playback is scheduled

When playback starts, the engine picks a moment a little in the future: at least 50 ms,
plus whatever the output device says its buffer adds. It queues audio, starts the output
at that moment, and from then on every block has a presentation time on the engine's
clock.

Devices take audio in buffers, so a device starts at its first buffer after that moment,
up to one buffer late. As soon as each sink reports when its first frame is heard, the
engine corrects the start once: it skips the frames the sink is late by, or plays
silence for the time it is early. Afterwards each sink sits on the schedule to within a
fraction of a millisecond.

`GET /api/v1/stats/latency` shows the result:

- the latency budget of each sink: one engine block, the audio queued for it, and the
  device's own latency, as the device reports it;
- `timeline_error_ms`: how far the master sink is from its schedule, from the last
  frame whose hearing time the device reported. On a local device it stays within a
  fraction of a millisecond. A value that keeps growing means the device's clock runs at
  a different rate from the computer's. `GET /api/v1/sinks` has the same reading for every
  sink.

## Time sync for network speakers

Network speakers need the daemon's clock to play each block at its presentation time.
Start the daemon with `--timesync-port <port>` and it answers clock-sync requests on that
UDP port. It is off by default.

The exchange is NTP-style: the speaker stamps a request, the daemon stamps when it arrives
and when it answers, and the speaker stamps the reply. From many such exchanges the
speaker estimates both the offset between the clocks and how fast they drift apart. Only
the fastest round trips count, so a congested network does not pull the estimate. In
simulation, with delays of 0.2–5 ms on each leg, a quarter-second offset and ±100 ppm of
drift, the estimate is within 1 ms.

Each message is a 36-byte UDP datagram. The reply is the same size as the request, so the
port cannot be used to amplify traffic.

| bytes | field |
|---|---|
| 0–3 | magic `ANTS` |
| 4 | version (1) |
| 5 | kind: 1 request, 2 response |
| 6–7 | reserved, zero |
| 8–11 | sequence number |
| 12–19 | `t1`: speaker send time (speaker clock, ns) |
| 20–27 | `t2`: daemon receive time (daemon clock, ns) |
| 28–35 | `t3`: daemon send time (daemon clock, ns) |

All fields are big-endian.

## Measuring sync with a microphone

`audio-ninja measure-sync` checks the speakers acoustically. It needs no daemon.

1. Generate a click track with one channel per speaker:

   ```bash
   audio-ninja measure-sync generate clicks.wav --channels 6
   ```

   Each channel clicks in turn, 500 ms apart, eight times over.

2. Put a microphone at the listening position, **start recording**, then play
   `clicks.wav` through the system.

3. Analyse the recording with the same settings:

   ```bash
   audio-ninja measure-sync analyze recording.wav --channels 6
   ```

   ```text
   Found 48 of 48 clicks

   channel  offset (ms)  spread (ms)  rounds
         0       +0.000       0.000       8
         1       +1.250       0.012       8
         2       +3.500       0.009       8
   ```

`offset` is when each channel's click arrived relative to channel 0; `spread` is how much
it varied between rounds. Offsets include the distance from each speaker to the
microphone, about 2.9 ms per metre, so equal distances give a pure sync reading. Add
`--json` for machine-readable output, or `--input-channel` to analyse another channel of a
multi-channel recording.

The analysis matches the known click shape against the recording and places each click to
a fraction of a sample. A speaker that is wired with reversed polarity, or much quieter
than the others, is still found. A speaker that is not heard at all is reported as such
rather than guessed. Keep the offsets under half the spacing (250 ms by default), or use a
larger `--spacing-ms`.

## Not yet

- Drift is measured, not corrected: correcting a drifting device needs resampling.
- The daemon does not yet apply measured offsets automatically; set them as per-route
  `delay_ms` (see the [API reference](../api/reference.md#sinks--routing)).
