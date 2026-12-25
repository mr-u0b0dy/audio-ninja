# Network speakers

`audio-ninja-speaker` turns any computer with an audio output into a speaker for Audio
Ninja: a Raspberry Pi with a DAC, an old laptop, a mini PC behind an amplifier. Each one
plays one channel of your layout, in time with every other speaker and with whatever is
wired to the daemon's computer.

It is Audio Ninja's own protocol, built for speakers you set up yourself. To use
Snapcast clients you already have, see [Snapcast speakers](snapcast.md).

## Start the daemon

```bash
audio-ninja-daemon --speaker-port 4850 --timesync-port 4851
```

- `--speaker-port` is where speakers say hello. Audio goes out from the same port.
- `--timesync-port` is the clock service speakers keep in step with. It is required.

Both listen on every network interface (`--speaker-bind` changes that). The HTTP API
stays on `--bind` (127.0.0.1 by default). The daemon announces the speaker port over mDNS
as `_audio-ninja._udp`, so speakers find it by themselves; `--no-mdns` turns the
announcement off.

Your firewall must let speakers reach UDP 4850 and 4851 (and UDP 5353 for mDNS).

## Start each speaker

```bash
audio-ninja-speaker --id living-left --name "Living room left"
```

- `--id` must stay the same: the daemon lists the speaker as `rtp:living-left` and saved
  wiring refers to it. It defaults to the machine's name. Use letters, digits, `-`, `_`
  and `.`.
- `--server 192.168.1.20` skips the mDNS search (port 4850 unless you add `:port`).
- `--output` picks the local output: `audio-ninja-speaker --list-outputs` lists them.
  The default is the system's default output. On a stereo output, both sides play the
  channel.

Every 10 seconds the speaker logs how it is doing:

```text
connected; clock in step (round trip 0.6 ms); playing opus, timing +0.12 ms;
4210 packets, 0 late, 0 frames lost, 0 underruns, 1 corrections, 12 frames slipped
```

## Assign speakers

Speakers appear as outputs once they have said hello:

```bash
audio-ninja sinks list
```

In the GUI, open **Speakers → Wiring** and pick the speaker as the output. From the
command line, a network speaker always uses channel 0:

```bash
audio-ninja layout set 5.1
audio-ninja routing set \
  FL=cpal:default@0 FR=cpal:default@1 C=cpal:default@2 LFE=cpal:default@3 \
  SL=rtp:living-left@0 SR=rtp:living-right@0
```

The wiring is saved. A speaker that is switched off keeps its place and plays again
when it comes back.

## Save bandwidth: Opus

A speaker gets uncompressed audio (PCM) unless you choose Opus for it:

```bash
audio-ninja sinks codec rtp:living-left opus
```

| Codec | Per speaker, 48 kHz | Sound |
|---|---|---|
| `pcm` (default) | about 820 kbit/s | lossless |
| `opus` | about 120 kbit/s | lossy, 96 kbit/s for one channel |

The numbers include network headers and were measured in a test with music-like sound. Use
Opus for speakers on busy Wi-Fi, or when you have many of them; keep PCM on a cable. The
choice is saved, works for a speaker that is switched off, and takes effect while playing
after a short gap. `pcm` goes back.

- Opus always runs at 48 kHz. Audio at another rate is converted for that speaker only.
- Speakers on Opus and on PCM play together: Opus audio is stamped earlier by exactly the
  time the codec needs (6.5 ms).
- `audio-ninja-speaker` from before Opus support keeps getting PCM. `audio-ninja sinks list`
  then says so; update the speaker to use Opus.

## Timing and sync

The daemon is the clock. Each speaker:

1. keeps an estimate of the daemon's clock from the time-sync service (one exchange a
   second, fastest round trips only);
2. receives each packet (10 ms of PCM or 20 ms of Opus) about 150 ms before it is due, stamped with the moment
   it must be heard;
3. starts its output so the first frame is heard on time, then checks every 50 ms when
   frames are actually heard. If that is more than 1 ms off, it skips or holds back
   that much audio at once. Smaller, steady differences (an output whose clock runs a
   little fast or slow) are followed by skipping or repeating single samples, at most
   4 every 50 ms, once the averaged difference passes 0.2 ms.

Pausing, seeking and stopping restart the stream: speakers drop what they have queued
and stop at once. A lost packet is filled in just before it is due, with silence for PCM and
with a guess at the missing sound for Opus. A packet that comes too late is dropped.

In the test suite, two speakers on one machine follow a daemon clock that is 3.7 s off
and 50 ppm fast. Both play every frame within 1 ms of when it is due (p95). The target on
real networks is 5 ms between speakers when wired and 10 ms on Wi-Fi. That has **not yet
been measured on real hardware**: check yours with `audio-ninja measure-sync` (see
[Sync](../processing/sync.md)).

## Limits

- **Large timing fixes are audible.** Drift is followed one sample at a time, which is
  hard to hear, but a jump of over 1 ms (after a stall or a clock step) skips or holds
  back that much audio at once.
- **One channel per speaker.** For a stereo pair, run two speakers (`--id`, `--output`)
  on one machine or use two machines.
- **No authentication or encryption.** Anyone on the network can connect a speaker or
  listen to the stream. Only turn the speaker port on in a network you trust.

## Protocol

Version 1, all UDP. A speaker sends a `hello` every second to the speaker port. It is a
6-byte header (`ANSP`, version 1, 0) and JSON:

```json
{"type": "hello", "id": "living-left", "name": "Living room left", "version": "0.1.0",
 "codecs": ["pcm", "opus"]}
```

`codecs` lists what the speaker decodes. It is optional: without it, or without `opus` in it,
the speaker gets PCM.

The daemon answers `{"type": "welcome", "timesync_port": 4851, "sample_rate": 48000}`. A
speaker that sends nothing for 5 seconds is gone; `{"type": "bye", "id": "..."}` leaves at
once.

Audio is RTP, one channel, the RTP timestamp counting frames. The payload type says what is
inside:

- 96: 16-bit big-endian PCM.
- 97: one Opus packet (RFC 6716). The sample rate is always 48000.

When the codec changes, the epoch changes too: drop what is queued and start a new decoder.
Each packet carries a one-byte header extension (RFC 8285, `0xBEDE`) with
element 1, 16 bytes, big-endian:

| bytes | field |
|---|---|
| 0–7 | when the first frame must be heard (daemon clock, ns) |
| 8–11 | sample rate |
| 12–13 | epoch: changes when queued audio must be dropped |
| 14–15 | reserved, zero |

The clock service is described in [Sync](../processing/sync.md#time-sync-for-network-speakers).
