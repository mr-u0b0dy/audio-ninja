---
title: Network protocols
---

What Audio Ninja sends to speakers on the network, for people who want to know what is supported or to write a speaker
of their own. To set speakers up, see the pages of each kind in [Speakers](index.md).

## Ports

| Kind | Port on the daemon's computer | Announced over mDNS as |
|---|---|---|
| Audio Ninja speakers | UDP 4850 (`--speaker-port`), and UDP 4851 for the clock (`--timesync-port`) | `_audio-ninja._udp` |
| Snapcast | TCP 1704 (`--snapcast-port`) | `_snapcast._tcp` |
| Sendspin | TCP 8927 (`--sendspin-port`) | `_sendspin-server._tcp` |
| AES67 | UDP 319 and 320 for PTP, TCP 8554 for RTSP (`--aes67-rtsp-port`) | `_ravenna_session._sub._rtsp._tcp`, and over SAP |
| Streams for DLNA, Google Cast and other players | TCP 8080, the port of the API | Not announced |

The first four are off until you give their option: `--aes67-dest` for AES67. The numbers are the usual ones, and only
those of PTP are fixed. `--no-mdns` stops the announcements. AES67 listens on the address it sends from. The others
listen on every network interface; `--speaker-bind`, `--snapcast-bind` and `--sendspin-bind` limit that.

## How early sound is sent

| Kind | Sent before it is heard |
|---|---|
| Audio Ninja speakers | 150 ms, or up to 450 ms for one whose output is slow |
| Snapcast | 250 ms |
| Sendspin | 300 ms in chunks of 20 ms, or up to 450 ms if a player asks for more |
| AES67 | The receivers' latency, 10 ms unless you change it |

## The Audio Ninja speaker protocol

Version 1, over UDP. A speaker sends a `hello` every second to the speaker port: a 6-byte header (`ANSP`, version 1,
0) and JSON.

```json
{"type": "hello", "id": "living-left", "name": "Living room left", "version": "0.2.0",
 "codecs": ["pcm", "opus"]}
```

| Field | Meaning |
|---|---|
| `id` | 1 to 64 letters, digits, `-`, `_` and `.` |
| `codecs` | What the speaker decodes. Without it, or without `opus` in it, it gets PCM |
| `mode` | What it asks to play: `channel:<speaker id>`, `stereo_zone` or `binaural`. Without it, it plays the channel wired to it |
| `facing` | A whole number of degrees to the right of the layout's front, for a mix |
| `latency_ms` | What its output needs from being handed sound until it is heard, up to 350. Without it, 0 |
| `battery` | How full its battery is: `{"percent": 72, "charging": false}`. `percent` is 0 to 100. Leave out `charging` if that isn't known, and all of it without a battery |

The daemon answers with the port of the clock service and the current sample rate, and with the `mode` if it
understood one:

```json
{"type": "welcome", "timesync_port": 4851, "sample_rate": 48000}
```

A speaker that says nothing for 5 seconds is gone. `{"type": "bye", "id": "living-left"}` leaves at once.

### Sound

Sound is sent 150 ms before it must be heard, or `latency_ms` and 100 ms before it if that is more.

Sound comes as RTP from the speaker port, to the address the `hello` came from. The RTP timestamp counts frames.

| Payload type | Content |
|---|---|
| 96 | One channel, 16-bit big-endian PCM, 480 samples in a packet |
| 97 | One channel, one Opus packet (RFC 6716) |
| 98 | Left and right interleaved, 16-bit big-endian PCM, 240 samples of each |
| 99 | Left and right, one Opus packet |

Opus is always at 48000 Hz, in packets of 20 ms. Types 98 and 99 go only to speakers that ask for `stereo_zone` or
`binaural`.

Each packet has a one-byte header extension (RFC 8285, `0xBEDE`) with element 1, 16 bytes, big-endian:

| Bytes | Field |
|---|---|
| 0–7 | When the first frame must be heard, on the daemon's clock, in ns |
| 8–11 | Sample rate |
| 12–13 | Epoch: when it changes, drop what is queued |
| 14–15 | Reserved, zero |

The epoch changes on pause, seek and stop, and when the codec changes. Start a new decoder then, and also when the
SSRC changes: that is a new stream.

### Clock service

Speakers learn the daemon's clock by asking for it, as with NTP. The speaker stamps a request, the daemon stamps when
it arrives and when it answers, and the speaker notes when the answer is back. Requests and answers are 36 bytes each,
so the port can't be used to multiply traffic. All fields are big-endian.

| Bytes | Field |
|---|---|
| 0–3 | `ANTS` |
| 4 | Version, 1 |
| 5 | 1 for a request, 2 for an answer |
| 6–7 | Reserved, zero |
| 8–11 | Sequence number |
| 12–19 | `t1`: sent by the speaker (speaker's clock, ns) |
| 20–27 | `t2`: received by the daemon (daemon's clock, ns), zero in a request |
| 28–35 | `t3`: sent by the daemon (daemon's clock, ns), zero in a request |

## Snapcast

| | |
|---|---|
| Written from | Snapcast's description of its binary protocol |
| Audio | One channel per client, 16-bit PCM, FLAC or Opus, at 44.1, 48, 88.2 or 96 kHz (Opus at 48) |
| Clients | Up to 64. A client's id is its host id, with `#2` and so on for more instances |
| Volume | Always 100 %. What clients report is ignored |
| Not supported | The control interface (JSON-RPC), so no Snapweb; passwords; encryption |

## Sendspin

| | |
|---|---|
| Written from | The Sendspin specification, core version 1, commit `ab78a8f` |
| Connections | Both directions, with announcement and search over mDNS (`_sendspin._tcp` for players that wait) |
| Encryption | Noise `KKpsk2`, both cipher suites |
| Pairing | A code that the player shows or speaks, a printed code, or a token |
| Roles | `player@v1` only |
| Audio | FLAC or PCM, 16 or 24-bit, mono or stereo (the channel on both sides), at 44.1 or 48 kHz. Files at other rates are converted. The player's preferred format, or else the first it lists that fits |
| Not supported | QR codes, Opus, volume and mute, titles and covers, and the controller and visualizer roles |

The daemon's identity is in `sendspin-key` and its pairings are in `sendspin-pairings`, next to the [setup
file](../reference/configuration.md#the-setup-file). Only you can read them on Linux and macOS.

## AES67

| | |
|---|---|
| Audio | One stream of 1 to 8 channels, 24-bit PCM (L24), packets of 1 ms, at 48 or 96 kHz. Files at other rates are converted to 48 |
| Transport | RTP over UDP and IPv4, multicast or to one address, TTL 32 (`--aes67-ttl`) |
| Clock | PTP version 2 (two-step, end-to-end delay), stamps on the PTP media clock (`mediaclk:direct=0`) |
| Announcement over SAP | SDP to 239.255.255.255 every 30 seconds and at every change. `--no-sap` turns it off |
| Announcement for RAVENNA | mDNS, with the stream's name as the instance. RTSP 1.0 answers `OPTIONS` and `DESCRIBE` at `/by-name/<name>` and `/by-id/<session id>`, and sends `ANNOUNCE` with a new SDP to receivers that stay connected. `--no-mdns` stops the announcement, `--aes67-rtsp-port 0` both |
| When you stop the daemon | It takes both announcements back |
| Not supported | RTSP `SETUP` and `PLAY` (receivers join the multicast group by themselves), NMOS, receiving streams |

When the daemon's clock and the network's drift apart, one sample is skipped or repeated now and then to keep in step.
