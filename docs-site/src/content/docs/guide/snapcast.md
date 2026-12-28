---
title: Snapcast speakers
---

Audio Ninja can act as a Snapcast server. Each speaker running a Snapcast client
(`snapclient` on a Raspberry Pi or a Linux box, or one of the ESP32 ports) plays one
channel of your layout, next to whatever is wired to the computer itself.

To play *from* a Snapcast server instead, see
[Play from Music Assistant or Snapcast](music-servers.md).

## Start the server

```bash
audio-ninja-daemon --snapcast-port 1704
```

The server listens on every network interface (`--snapcast-bind` changes that) and
announces itself over mDNS as `_snapcast._tcp`, so clients can find it on their own.
Use `--no-mdns` to turn the announcement off.

Your firewall must let speakers reach TCP port 1704 (and UDP 5353 for mDNS).

## Connect each speaker

On each speaker, start the client with a name that stays the same:

```bash
snapclient --hostID living-left tcp://192.168.1.20:1704
```

`--hostID` sets the client id. Without it, the client uses its MAC address, which changes
if the speaker switches from Ethernet to Wi-Fi. If the speaker runs Avahi (or Bonjour), you
can leave out the address and it finds the server by itself.

Connected clients appear as outputs named after the speaker's host name, with ids like
`snapcast:living-left`:

```bash
audio-ninja sinks list
```

## Assign speakers

In the app, open **Room**, press what a speaker plays on and pick the client.
From the command line, a Snapcast client always uses channel 0:

```bash
audio-ninja layout set 5.1
audio-ninja routing set \
  FL=cpal:default@0 FR=cpal:default@1 C=cpal:default@2 LFE=cpal:default@3 \
  SL=snapcast:living-left@0 SR=snapcast:living-right@0
```

The wiring is saved. A speaker that is switched off keeps its place: Audio Ninja drops
its audio until it reconnects, then it plays again.

## Save bandwidth: FLAC and Opus

Each client gets uncompressed audio (PCM) unless you choose otherwise. On busy Wi-Fi,
pick a compressed format for that client:

```bash
audio-ninja sinks codec snapcast:living-left opus
```

| Codec | Per client, 48 kHz | Sound |
|---|---|---|
| `pcm` (default) | about 780 kbit/s | lossless |
| `flac` | about 500 kbit/s, less for quiet music | lossless |
| `opus` | about 110 kbit/s | lossy, 96 kbit/s for one channel |

The numbers include Snapcast's own headers and were measured in a test with music-like
sound. The choice is saved, works for a client that is switched off, and takes effect while
playing after a short gap. `pcm` goes back.

Opus always runs at 48 kHz: audio at another rate is converted for that client only. A
client on Opus plays in step with the others, because its audio is stamped earlier by exactly
the time the codec needs (6.5 ms).

## Timing and sync

Audio Ninja is the clock for every Snapcast client. Each client keeps its own clock in
step with the daemon's through the Snapcast protocol. Every block of audio is stamped
with the moment the local outputs play it, so all speakers play it together.

- Audio is sent 250 ms before it is due, so playback starts about 270 ms after you
  press Play.
- Pausing, seeking and stopping drop the audio already sent, so the speakers stop at once.
- If a speaker sounds late because of its own amplifier or DSP, delay the other speakers
  with each route's `delay`, or tell the client with `snapclient --latency <ms>`.

The target is speakers within 5 ms of each other on a wired network. It has not yet been
measured on real hardware: check yours with `audio-ninja measure-sync` (see
[Sync](../processing/sync.md)).

## Limits

- **One channel per client.** A stereo speaker pair needs two clients (two devices, or two
  instances with `--instance`).
- **Volume is fixed at 100 %.** Audio Ninja sends every client full volume and does not
  act on volume reports from clients. Set levels with each route's `trim`.
- **No control API.** Snapcast's JSON-RPC control (Snapweb, the Home Assistant
  integration) is not provided: Audio Ninja's own API controls everything.
- **No authentication.** Anyone on the network can connect a client. Only start the server
  on networks you trust.

Tested with snapclient 0.35.0 (PCM) and 0.27.0 (PCM, FLAC and Opus) on Linux, on one
machine. ESP32 clients have not been tested yet.
