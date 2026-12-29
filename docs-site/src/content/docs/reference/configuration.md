---
title: Configuration Guide
---

How to start the daemon, who can reach it, and how it keeps your setup between runs.

## Daemon options

```text
audio-ninja-daemon [OPTIONS]

  -p, --port <PORT>            HTTP API port [default: 8080, or port under [api]]
  -b, --bind <ADDRESS>         Address the API listens on [default: 127.0.0.1, or bind under [api]]
      --require-token-for-loopback
                               Ask for the API token from this computer too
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
      --no-mdns                No mDNS: no announcements (AirPlay senders and Sendspin servers can't find it), no search for Sendspin players or a Snapcast server
      --config <FILE>          Where the setup is kept [default: see below]
      --no-config              Neither read nor save the setup
```

`--output auto` uses the default audio device, or discards audio at real-time pace when
there is none. `null` always discards: use it on headless machines and in tests.

## Remote access and the API token

Out of the box the daemon listens on `127.0.0.1`, so only programs on the same computer
can reach it. To control it from a phone, tablet or another computer, turn remote access
on by listening on a network address:

```bash
audio-ninja-daemon --bind 0.0.0.0
```

or keep it in the setup file (flags win over the file):

```toml
[api]
bind = "0.0.0.0"
port = 8080
```

The first time the daemon starts with remote access on, it makes a random **API token**
and saves it in `api-token` next to the setup file (readable only by you on Linux and
macOS; on Windows it sits in your own profile folder). Every request from another device
must send it:

```bash
# On the daemon computer: show the token
audio-ninja token show

# On another computer
audio-ninja --daemon http://192.168.1.20:8080 --token <token> status
export AUDIO_NINJA_TOKEN=<token>      # or set it once for the CLI and TUI
curl -H "Authorization: Bearer <token>" http://192.168.1.20:8080/api/v1/status
```

A request without the token, or with a wrong one, gets `401 Unauthorized`.

- **This computer** doesn't need the token, so the CLI, TUI and desktop app keep working
  without setup. If a reverse proxy on the same machine forwards requests from the
  network, every request looks local: start the daemon with
  `--require-token-for-loopback` (or `require_token_for_loopback = true` under `[api]`).
  Then the CLI on the daemon computer reads the token file by itself, and the desktop
  app asks for the token as its **Code**.
- **The app in a browser**: the daemon serves it at its own address, such as
  `http://192.168.1.20:8080`. The page loads without the token and then asks for it, as its **Code**.
- **Desktop app**: to control another computer, add its address and token under
  **Settings → Add a daemon** (see
  [Controlling another computer](../get-started/the-app.md#controlling-another-computer)).
- **Changing the token**: `audio-ninja token rotate` makes a new one straight away; the
  old one stops working, so give the new one to your other devices.
- **Plain HTTP**: the token and everything else travel unencrypted. Turn remote access on
  only on a network you trust.
- **Other web pages** get `403`, token or not. The app's own page is accepted at an IP address,
  `localhost`, a name without a dot (`studio`) or one ending in `.local`, `.lan`, `.internal` or
  `.home.arpa`. If you reach the daemon by another name, or through a reverse proxy, start it with
  that address: `--allow-origin https://music.example.com`.
- **`--no-config`**: the token isn't saved; the daemon makes a new one each start and
  prints it in its log.

## The setup file

The daemon remembers your setup: the speaker layout, which sink each speaker plays on
(with its trim and delay), the default sink, the processing settings and
[bass management](../room/bass-management.md). It reads the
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

version = 3
default_sink = "cpal:hdmi:CARD=PCH,DEV=0"
zones = ["http:kitchen"]

[processing]
headroom_db = 3.0
binaural = false
volume_db = -6.0
spread = "front"
loudness = "film_home"
drc = "music"

# Bass management; absent while every speaker is large and the LFE 10 dB up
[bass]
lfe_gain_db = 10.0

[[bass.speakers]]
speaker_id = "SL"
size = "small"
crossover_hz = 100.0

[layout]
name = "5.1"
based_on = "5.1"

[[layout.speakers]]
id = "FL"
name = "Front left"
label = "M+030"
kind = "full_range"
azimuth = -30.0
elevation = 0.0
distance = 1.0
max_spl_db = 110.0
latency = 0.0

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

# The play queue (see Internet radio and the play queue); `current` is the
# id of the item last played.
[queue]
current = "5bf4571a-85e0-40b6-b4e9-d3c64ff79774"

[[queue.items]]
id = "5bf4571a-85e0-40b6-b4e9-d3c64ff79774"
file = "/home/me/music/one.flac"

[[queue.items]]
id = "9bcd12c4-9498-419e-9a98-2318488decb9"
url = "https://radio.example/stream.mp3"
title = "Morning radio"

[[queue.items]]
id = "c0a1f2c4-6a0e-4b0e-9d3b-4c1f0a7b2d11"
library = "music/An Album/01 Song.flac"
title = "Song"

# The music library (see Music library and uploads). The daemon reads these
# folders and never writes to them. Uploads are deleted after `keep_days`
# (0 keeps them), and the oldest when they pass `max_total_mb`.
[[library.folders]]
id = "music"
name = "Music"
path = "/home/me/Music"

[library.uploads]
enabled = true
max_file_mb = 500
max_total_mb = 5000
keep_days = 30

# DLNA renderers you have used (see DLNA and Sonos speakers), so their
# zones work before they are found again. `format` is optional.
[[dlna]]
udn = "RINCON_000E58A0B1C201400_MR"
name = "Kitchen"
location = "http://192.168.1.20:1400/xml/device_description.xml"
buffer_ms = 2000
format = "flac"

# Google Cast devices you have used (see Google Cast speakers), likewise.
[[cast]]
id = "5f9ec1b3ed5979bb4530745bdbe1f4a0"
name = "Den"
address = "192.168.1.30:8009"
buffer_ms = 3000
format = "wav"

# What phones and apps can play to (see Play from your phone). All are off
# unless turned on; `identity` is made by the daemon.
[receivers]
policy = "last_wins"

[receivers.dlna]
enabled = true
name = "Living room"
identity = "119da4f2-d32d-46d7-b87a-1654e88e3f2d"

[receivers.airplay]
enabled = false

# See Play from Music Assistant or Snapcast. Without `server`, the first
# Snapcast server on the network is used.
[receivers.snapcast]
enabled = true
server = "192.168.1.5"

# The daemon keeps `last_server`: the Sendspin server that played last goes
# first when two want to play.
# With `unpaired_access = false` only paired servers may play.
[receivers.sendspin]
enabled = false
unpaired_access = false

# The MQTT broker for Home Assistant (see Home Assistant). Off without
# `broker`. The password is not here but in `mqtt-password` next to this file:
# set it with `audio-ninja mqtt connect`.
[mqtt]
broker = "homeassistant.local"
username = "audio-ninja"

# Network speakers and Snapcast clients that get FLAC or Opus; the others
# get PCM.
[[codecs]]
sink_id = "rtp:living-left"
codec = "opus"

# How outputs of this computer are used, where you chose it (see Bluetooth
# speakers). `use_as` is speakers, stereo_zone or one_speaker; what is left
# out is up to the daemon.
[[outputs]]
sink_id = "cpal:JBL Flip 5"
bluetooth = true
use_as = "one_speaker"
latency_ms = 240

# Saved layouts; `active_layout` at the top of the file names the one in use.
# `routes` is its wiring when it was last in use.
[[saved_layouts]]
id = "living-room"

[saved_layouts.layout]
name = "Living room"
based_on = "5.1"

[[saved_layouts.layout.speakers]]
id = "FL"
# ... as in [[layout.speakers]]

[[saved_layouts.routes]]
speaker_id = "FL"
# ... as in [[routes]]
```

Every section is optional. Missing settings take their defaults. An `[api]` section
(see [Remote access](#remote-access-and-the-api-token)) appears only when you add one.

Files written by older versions load as they are; the daemon writes `version = 3` the
next time it saves. Layouts from before version 3 (speakers with a `role` and an `x`,
`y`, `z` position) are converted on loading: each speaker keeps its id, so its routes
are unchanged, gets the BS.2051 label and name for its role, and keeps its position
as azimuth, elevation and distance.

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

See the [CLI guide](command-line.md) and the [API reference](../api/reference.md) for every
command.

### Standard layouts

`layout set` accepts `stereo` (or `2.0`), `2.1`, `3.1`, `quad` (or `4.0`), `5.1`,
`5.1.2`, `7.1`, `7.1.4` and `9.1.6`.

```text
5.1:  FL (-30°)  C (0°)  FR (30°)
      SL (-110°)          SR (110°)
      LFE
```

Azimuths are measured from straight ahead, positive to the right.

### Your own layout

Any arrangement of 1 to 64 speakers works. Give each speaker an id that you choose (it
never changes, and routes use it), a name, a position (azimuth, elevation, distance) or
an ITU-R BS.2051 label such as `M+030` or `LFE1`, and say which ones are subwoofers. You
can rename, move or relabel speakers later without losing their routes. Set it with
`POST /api/v1/layout`; the [API reference](../api/reference.md#layout-configuration)
has the details. Stereo zones fold a custom layout into stereo by each speaker's label
or position, so ids don't need to follow any naming.

A file made for another layout is placed on your speakers by position; see
[Any mix on any room](../room/any-mix.md).

To start from a ready-made one, see [Preset speaker layouts](../room/preset-layouts.mdx). To keep
several layouts and switch between them, see [Saved speaker
layouts](../room/saved-layouts.md).

## Logging

`--verbose` switches the daemon's and engine's logs from `info` to `debug`.

## Next steps

- **[Sync](../speakers/sync.md)**: check and measure speaker timing
- **[Calibration](../room/calibration.md)**: optimise your room
- **[API reference](../api/reference.md)**: every endpoint
