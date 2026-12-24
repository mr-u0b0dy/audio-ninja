# Configuration Guide

How to start the daemon, and how it keeps your setup between runs.

## Daemon options

```text
audio-ninja-daemon [OPTIONS]

  -p, --port <PORT>            HTTP API port [default: 8080]
  -b, --bind <ADDRESS>         Bind address [default: 127.0.0.1]
  -v, --verbose                Debug logging
      --allow-origin <ORIGIN>  Another browser origin allowed to call the API (repeatable)
      --output <auto|cpal|null>
                               Default audio output [default: auto]
      --timesync-port <PORT>   Answer clock-sync requests from network speakers (off unless given)
      --speaker-port <PORT>    Accept audio-ninja-speaker speakers; needs --timesync-port (off unless given)
      --speaker-bind <ADDR>    Address speakers reach the speaker port and time sync on [default: 0.0.0.0]
      --snapcast-port <PORT>   Act as a Snapcast server; each client is one speaker (off unless given)
      --snapcast-bind <ADDR>   Address the Snapcast server listens on [default: 0.0.0.0]
      --sendspin-port <PORT>   Act as a Sendspin server for players (usually 8927; off unless given)
      --sendspin-bind <ADDR>   Address the Sendspin server listens on [default: 0.0.0.0]
      --aes67-dest <ADDR:PORT> Send an AES67 stream to this multicast group (off unless given)
      --aes67-channels <N>     Channels in the AES67 stream, 1-8 [default: 2]
      --aes67-name <NAME>      Name receivers show [default: Audio Ninja]
      --aes67-source <IPV4>    This machine's address on the audio network [default: route to the group]
      --aes67-latency-ms <MS>  Latency the AES67 receivers are set to [default: 10]
      --aes67-ptp <MODE>       PTP role: auto, lead or follow [default: auto]
      --aes67-ptp-domain <N>   PTP domain [default: 0]
      --aes67-ttl <N>          Multicast TTL of the stream [default: 32]
      --no-sap                 Don't announce the AES67 stream with SAP
      --no-mdns                No mDNS: no announcements, no search for Sendspin players
      --config <FILE>          Where the setup is kept [default: see below]
      --no-config              Neither read nor save the setup
```

`--output auto` uses the default audio device, or discards audio at real-time pace when
there is none. `null` always discards: use it on headless machines and in tests.

## The setup file

The daemon remembers your setup: the speaker layout, which sink each speaker plays on
(with its trim and delay), the default sink, and the processing settings. It reads the
file at start and rewrites it after every change, so a restart brings everything back.

| Platform | Default location |
|---|---|
| Linux | `~/.config/audio-ninja/daemon.toml` (or `$XDG_CONFIG_HOME/audio-ninja/daemon.toml`) |
| macOS | `~/Library/Application Support/audio-ninja/daemon.toml` |
| Windows | `%APPDATA%\audio-ninja\daemon.toml` |

Use `--config <FILE>` to keep it somewhere else, or `--no-config` to start fresh every
time without saving.

`audio-ninja config` (or `GET /api/v1/config`) shows where the file is, what it holds,
and any problems the daemon had with it.

### What it looks like

```toml
# Audio Ninja daemon setup. The daemon rewrites this file when the setup
# changes; edit it only while the daemon is stopped.

version = 1
default_sink = "cpal:hdmi:CARD=PCH,DEV=0"
zones = ["http:kitchen"]

[processing]
headroom_db = 3.0
binaural = false
volume_db = -6.0
loudness = "film_home"
drc = "music"

[layout]
name = "5.1"

[[layout.speakers]]
id = "FL"
role = "FrontLeft"
max_spl_db = 110.0
latency = 0.0

[layout.speakers.position]
x = -0.5
y = 1.0
z = 0.0

# ... one [[layout.speakers]] per speaker

[[routes]]
speaker_id = "FL"
sink_id = "cpal:hdmi:CARD=PCH,DEV=0"
channel = 0
trim_db = -2.0
delay_ms = 0.0

# HTTP audio streams; `zones` above lists the stereo zones playing the
# whole layout (see HTTP audio streams).
[[http_streams]]
name = "kitchen"
buffer_ms = 1000
```

Every section is optional. Missing settings take their defaults.

### When something cannot be restored

- **A device is missing at startup.** Say the routes point at an interface that is
  unplugged. The daemon plays with auto routing and shows a warning, but **keeps the
  routes in the file**, so they come back when the device does. A stored default sink
  that cannot open is treated the same way.
- **The file cannot be read as TOML.** The daemon moves it to `daemon.toml.invalid`
  (it never deletes it), starts with defaults, and shows a warning.
- **The file was written by a newer version.** The daemon leaves it untouched and does
  not save changes until you upgrade or move the file away.
- **Saving fails** (for example, a read-only disk). The change still takes effect; the
  daemon logs a warning, and `audio-ninja config` shows it.

The file is read only at startup. Edit it by hand only while the daemon is stopped,
because the daemon overwrites it on the next change.

## Setting things up

Every setting can be changed while the daemon runs, from the CLI or the API, and is
saved straight away.

```bash
audio-ninja layout set 5.1
audio-ninja sinks list
audio-ninja routing set FL=null:8@0 FR=null:8@1 C=null:8@2 LFE=null:8@3 \
    SL=null:8@4,delay=3 SR=null:8@5,delay=3
audio-ninja routing tone SL            # check that SL is the speaker you think it is
audio-ninja routing tone-off
audio-ninja processing set --loudness film_home --drc music
```

See the [CLI guide](cli-tui.md) and the [API reference](../api/reference.md) for every
command.

### Standard layouts

`layout set` accepts `stereo` (or `2.0`), `2.1`, `3.1`, `quad` (or `4.0`), `5.1`,
`5.1.2`, `7.1` and `7.1.4`.

```text
5.1:  FL (-30°)  C (0°)  FR (30°)
      SL (-110°)          SR (110°)
      LFE
```

## Logging

`--verbose` switches the daemon's and engine's logs from `info` to `debug`.

## Next steps

- **[Sync](/processing/sync.md)**: check and measure speaker timing
- **[Calibration](/processing/calibration.md)**: optimise your room
- **[API reference](/api/reference.md)**: every endpoint
