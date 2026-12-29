---
title: AES67 stream
---

Audio Ninja can send one AES67 stream: up to 8 channels of 24-bit audio that AES67
receivers (Dante devices in AES67 mode, RAVENNA and Livewire gear, software receivers)
subscribe to. The stream is one output, `aes67`, and you route speakers of your layout to
its channels.

:::caution[Experimental]
This is written from the public RFCs that AES67 builds on (RTP, SDP, SAP, PTP clock
signalling). It is tested against receivers written for those tests, not yet against
real AES67 equipment. Please report what works and what doesn't.
:::

## Start the daemon

```bash
sudo audio-ninja-daemon --aes67-dest 239.69.1.10:5004 --aes67-channels 8
```

- `--aes67-dest` is the multicast group and port receivers subscribe to. Pick a group
  no other stream uses.
- `--aes67-source` is this machine's address on the audio network. By default it is the
  address of the route to the group. Set it on machines with several networks.
- `--aes67-name` is the name receivers show (default "Audio Ninja").

The daemon also runs a PTP clock (IEEE 1588, UDP ports 319 and 320). Those ports need
privileges: run the daemon as root or give it the capability:

```bash
sudo setcap cap_net_bind_service=+ep "$(command -v audio-ninja-daemon)"
```

Another PTP program on the same machine (such as `ptp4l`) will conflict with it.

## Clock: PTP

AES67 devices share one clock, the PTP grandmaster. With `--aes67-ptp auto` (the
default) Audio Ninja follows the best grandmaster on the network, and becomes the
grandmaster itself when there is none. It steps aside as soon as a better one appears:
Audio Ninja announces itself with priority 250, so dedicated grandmasters and most
devices win. `--aes67-ptp lead` always leads; `--aes67-ptp follow` never does.
`--aes67-ptp-domain` sets the PTP domain (default 0).

Audio Ninja's PTP is software only: expect its time to be within tens of microseconds,
not the sub-microsecond of hardware PTP. That is well inside a receiver's latency
buffer, but it is not suited to sample-accurate mixing with other sources on the same
receiver.

Check the clock and the stream with:

```bash
audio-ninja aes67
```

`audio-ninja aes67 --sdp` prints only the SDP, for receivers that take an SDP file
rather than listening for SAP (with `--no-sap`, for example). The same information is
at `GET /api/v1/aes67`.

It shows the PTP role (`leading`, `following` or `listening`), the grandmaster, whether
the clock is synced, and the SDP receivers are given.

## Latency

A receiver plays each packet a set latency (its "link offset") after the packet's
timestamp. Set every receiver of this stream to the same latency as
`--aes67-latency-ms` (default 10 ms). Then its speakers play in time with the other
outputs. If a receiver uses a different value, its speakers are early or late by the
difference.

## Announcement: SAP

The stream is announced with SAP to 239.255.255.255 every 30 seconds. Receivers that
browse SAP (Dante Controller with AES67 enabled, most RAVENNA and software receivers)
list it by its name. The announcement is withdrawn when the daemon stops with Ctrl-C.
`--no-sap` turns it off; then give receivers the SDP by hand.

## Route speakers to it

```bash
audio-ninja sinks list
audio-ninja layout set 5.1
audio-ninja routing set \
  FL=aes67@0 FR=aes67@1 C=aes67@2 LFE=aes67@3 SL=aes67@4 SR=aes67@5
```

Or open **Room** in the app, press what a speaker plays on and pick the AES67 stream.
Speakers on other outputs (the local device, network speakers) stay in time with it.

## What is supported

| | |
|---|---|
| Audio | L24, 1 ms packets, 1–8 channels, 48 or 96 kHz (files at other rates are resampled to 48 kHz) |
| Transport | RTP over UDP/IPv4, multicast or unicast, TTL 32 (`--aes67-ttl`) |
| Clock | PTPv2 (two-step, end-to-end delay); stamps on the PTP media clock (`mediaclk:direct=0`) |
| Discovery | SAP with SDP; no RAVENNA RTSP or mDNS, no NMOS |

The stream only flows while something plays; receivers show no signal in between. If
the daemon's clock and the grandmaster drift apart, a single sample is skipped or
repeated now and then to keep in step.
