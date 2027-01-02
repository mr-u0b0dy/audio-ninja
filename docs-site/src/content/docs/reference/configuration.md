---
title: Settings and the setup file
---

The options of `audio-ninja-daemon`, who may reach it, and the file it keeps your setup in.

## Daemon options

```bash
audio-ninja-daemon --bind 0.0.0.0 --verbose
```

`audio-ninja-daemon --help` prints the same list as this one. If it runs in the
background, as after an installer or a package, it takes them from
[a file](../get-started/background-service.md#give-it-options).

<!-- From the program, by crates/daemon/src/docs.rs -->

| Option | What it does |
|---|---|
| `-p, --port <PORT>` | HTTP API port [default: 8080, or `port` under `[api]` in the setup file] |
| `-b, --bind <BIND>` | Address the HTTP API listens on [default: 127.0.0.1, or `bind` under `[api]` in the setup file]. Any address other than loopback (e.g. 0.0.0.0) lets other devices in, and they need the API token |
| `--require-token-for-loopback` | Ask for the API token from this computer too, not just from other devices (use it behind a reverse proxy on the same machine) |
| `-v, --verbose` | Enable verbose logging |
| `--allow-origin <ORIGIN>` | Another browser origin allowed to call the API, besides the app (repeatable), e.g. `--allow-origin https://music.example.com` for a reverse proxy |
| `--output <OUTPUT>` | Audio output: `auto` (default device, or null if there is none), `cpal` (default device, required) or `null` (discard at real-time pace). Default: `auto` |
| `--timesync-port <PORT>` | Answer clock-sync requests from network speakers on this UDP port (on the bind address, or on --speaker-bind when network speakers are on). Off unless given |
| `--speaker-port <PORT>` | Accept Audio Ninja network speakers (`audio-ninja-speaker`) on this UDP port (usually 4850): each becomes a one-channel output. Needs --timesync-port. Off unless given |
| `--speaker-bind <ADDR>` | Address network speakers reach the speaker port and time sync on. Default: `0.0.0.0` |
| `--snapcast-port <PORT>` | Act as a Snapcast server on this TCP port (usually 1704): every snapclient that connects becomes a one-channel output. Off unless given |
| `--snapcast-bind <ADDR>` | Address the Snapcast server listens on. Default: `0.0.0.0` |
| `--sendspin-port <PORT>` | Act as a Sendspin server for players on this TCP port (usually 8927): players connect to it, and players announced on the network are connected to. Each becomes a one-channel output. Off unless given |
| `--sendspin-bind <ADDR>` | Address the Sendspin server listens on. Default: `0.0.0.0` |
| `--aes67-dest <ADDR:PORT>` | Send an AES67 stream to this multicast group (e.g. 239.69.1.10:5004). The stream is the output `aes67`. Off unless given |
| `--aes67-channels <N>` | Channels in the AES67 stream (1-8). Default: `2` |
| `--aes67-name <NAME>` | Name receivers show for the AES67 stream. Default: `Audio Ninja` |
| `--aes67-source <IPV4>` | This machine's address on the audio network [default: the route to --aes67-dest] |
| `--aes67-latency-ms <MS>` | Latency (link offset) the AES67 receivers are set to, in ms. Default: `10` |
| `--aes67-ptp <MODE>` | PTP role: auto (lead unless a better grandmaster is present), lead, or follow. Default: `auto` |
| `--aes67-ptp-domain <N>` | PTP domain. Default: `0` |
| `--aes67-ttl <N>` | Multicast TTL of the AES67 stream. Default: `32` |
| `--aes67-rtsp-port <PORT>` | TCP port on which RAVENNA equipment reads the description of the AES67 stream (RTSP). 0 turns it off. Default: `8554` |
| `--no-sap` | Don't announce the AES67 stream with SAP |
| `--no-mdns` | Don't use mDNS: no announcements (this daemon for the Android app, Snapcast, speaker port, Sendspin, the AES67 stream for RAVENNA, the AirPlay and Sendspin receivers) and no search for Sendspin players or a Snapcast server to play from |
| `--config <FILE>` | File the setup (layout, routing, default sink, processing) is kept in [default: \<config dir>/audio-ninja/daemon.toml] |
| `--no-config` | Neither read nor save the setup |
| `--http-stream <NAME>` | Serve an HTTP audio stream named NAME (the stereo-zone sink `http:NAME`, at /stream/http:NAME.wav\|.l16\|.flac). Repeatable; streams made through the API are saved in the setup instead |
| `--no-dlna-search` | Don't search for DLNA/UPnP renderers (Sonos included) with SSDP. Renderers saved in the setup are still known |
| `--no-cast-search` | Don't look for Google Cast devices and speaker groups with mDNS. Devices saved in the setup are still known |
| `--no-update-check` | Don't ask GitHub once a day whether a newer version is out. Asking on demand still works |

<!-- By hand from here -->

How to use the outputs that need an option is on their own pages: [network speakers](../speakers/network-speakers.md),
[Snapcast](../speakers/snapcast.md), [Sendspin](../speakers/sendspin.md), [AES67](../speakers/aes67.md),
[HTTP audio streams](../speakers/http-stream.md), [DLNA and Sonos](../speakers/dlna.md) and
[Google Cast](../speakers/google-cast.md).

## Remote access and the API token

The daemon listens on `127.0.0.1`, so only programs on the same computer reach it. To control it from a phone, a tablet
or another computer, let it listen on the network:

```bash
audio-ninja-daemon --bind 0.0.0.0
```

Or put that in the [setup file](#the-setup-file). An option on the command line wins over the file:

```toml
[api]
bind = "0.0.0.0"
port = 8080
```

The first time it starts like this, the daemon makes a random **API token** and saves it in `api-token` next to the
setup file. Every request from another device needs it. The app shows it under **Settings → Phones and other computers**,
with a QR code for the [Android app](../android/index.md). In a terminal on the daemon's computer:

```bash
audio-ninja token show
```

Then use it on the other one:

```bash
export AUDIO_NINJA_TOKEN=paste-the-token-here
audio-ninja --daemon http://192.168.1.20:8080 status
curl -H "Authorization: Bearer $AUDIO_NINJA_TOKEN" http://192.168.1.20:8080/api/v1/status
```

A request with no token, or a wrong one, gets `401 Unauthorized`.

- **In a browser**, open the daemon's address, such as `http://192.168.1.20:8080`. The page asks for the token, which it
  calls the **Code**.
- **In the desktop window**, add the other computer under **Settings → Add a daemon**: see
  [Connect the desktop app](../get-started/phone-and-other-computers.md#connect-the-desktop-app).
- **On the daemon's own computer** nothing needs the token.
- **Phones find the daemon** by an announcement on the network (mDNS, `_audio-ninja._tcp`) with the computer's name, the
  address and the version. The token isn't in it. `--no-mdns` turns it off.
- **To change it**, run `audio-ninja token rotate`. The old one stops working at once.
- **With `--no-config`** the token isn't saved. The daemon makes a new one at each start and prints it in its log.

:::caution[Not encrypted]
The token, and everything else, travels as plain HTTP. Turn remote access on only in a network you trust.
:::

### Behind a reverse proxy

A proxy on the daemon's computer makes every request look local, so none would need the token. Start the daemon with
`--require-token-for-loopback`, or set `require_token_for_loopback = true` under `[api]`. The command line on that
computer then reads the token from its file, and the desktop window asks for the **Code**.

The daemon refuses requests from web pages it doesn't know with `403`, token or not. It accepts its own page at an IP
address, at a name without a dot (`studio`), and at names ending in `.local`, `.localhost`, `.lan`, `.internal` or
`.home.arpa`. If you open it under another name, or over `https`, name that address:

```bash
audio-ninja-daemon --require-token-for-loopback --allow-origin https://music.example.com
```

## The setup file

The daemon saves every change you make, in the app, on the command line or over the API, and reads the file when it
starts. A restart brings everything back.

| System | The file |
|---|---|
| Linux | `~/.config/audio-ninja/daemon.toml`, or below `$XDG_CONFIG_HOME` if that is set |
| macOS | `~/Library/Application Support/audio-ninja/daemon.toml` |
| Windows | `%APPDATA%\audio-ninja\daemon.toml` |

`--config <FILE>` keeps it somewhere else, and `--no-config` starts afresh every time without saving.
`audio-ninja config` shows where it is, what is in it, and what the daemon couldn't restore.

:::caution[Edit it only while the daemon is stopped]
The daemon reads the file once, at the start, and writes all of it again at the next change. It ignores a name it
doesn't know, and drops it then.
:::

Secrets aren't in it. Files next to it hold them: `api-token`, `mqtt-password` (for Home Assistant's broker),
`auracast-code` (for listeners of the Auracast broadcast), and those whose names start with `sendspin`, by which paired
Sendspin servers and players know the daemon. The ears that you [loaded for
headphones](../sound/headphones.md#use-other-ears) are next to it too, in `own.ears`, and so is the folder `playlists`,
with a file for each [playlist](../listen/playlists.md). Copy all of these as well when you
move a setup to another computer.

What the daemon has read from the tags of your music is in `library-index.jsonl`, next to the
[folder for uploads](../listen/send-files.md#where-uploads-go-and-for-how-long). It needs no copy: the daemon writes it
again when it is gone.

### What is in it

Every part is optional. What is missing has its default.

| Part | What it holds | More |
|---|---|---|
| `version` | The version of the file's format, now 3 | |
| `default_sink` | The output that plays while no speaker is wired | |
| `zones` | The stereo zones: outputs that play the whole layout as stereo | [HTTP audio streams](../speakers/http-stream.md) |
| `active_layout` | The saved layout in use | [Saved layouts](../room/saved-layouts.md) |
| `[api]` | `bind`, `port` and `require_token_for_loopback` | [Remote access](#remote-access-and-the-api-token) |
| `[processing]` | Volume, loudness, dynamic range, tone, headphones and whose ears they play for, and where stereo plays | [`POST /processing`](../api/reference.md#post-processing) |
| `[bass]` | Small speakers, their crossovers, the LFE gain | [Bass management](../room/bass-management.md) |
| `[layout]` | The speakers in use | [`POST /layout`](../api/reference.md#post-layout) |
| `[[routes]]` | Which channel of which output each speaker plays on, with `trim_db`, `delay_ms` and `peq` | [`POST /routing`](../api/reference.md#post-routing) |
| `[[saved_layouts]]` | The layouts to switch between, each with its wiring | [Saved layouts](../room/saved-layouts.md) |
| `[seats]` | Where you sit, if not at the main seat, and the saved seats | [Centre the sound on your seat](../room/follow-the-listener.md) |
| `[queue]` | The play queue, shuffle and repeat | [Play several things in a row](../listen/queue.md) |
| `[library]` | Music folders and how uploads are kept | [Music library and uploads](../listen/music-library.md) |
| `[receivers]` | What phones, apps and music servers can play to | [Play from your phone](../listen/receivers.md), [Music Assistant and Snapcast](../listen/music-servers.md) |
| `[mqtt]` | The broker of Home Assistant | [Home Assistant](../home-assistant.md) |
| `[auracast]` | The Auracast broadcast | [Broadcast with Auracast](../speakers/auracast.md) |
| `[updates]` | `automatic`: look for a newer version once a day | [Update Audio Ninja](../get-started/update.md) |
| `[[http_streams]]` | Streams that players fetch | [HTTP audio streams](../speakers/http-stream.md) |
| `[[dlna]]`, `[[cast]]` | Devices you have used, so that they work before they are found again | [DLNA and Sonos](../speakers/dlna.md), [Google Cast](../speakers/google-cast.md) |
| `[[codecs]]` | Network speakers and Snapcast clients that get FLAC or Opus. The others get PCM | [Network speakers](../speakers/network-speakers.md) |
| `[[outputs]]` | How an output of this computer is used, where you chose it | [Bluetooth](../speakers/bluetooth.md) |
| `[room_noise]` | Playing louder while the room is noisy | [Stay audible over room noise](../sound/room-noise.md) |
| `[anti_noise]` | The microphone for less of a hum at your seat. That it is on isn't saved | [Cancel hum at your seat](../sound/anti-noise.md) |
| `[[inputs]]` | Inputs that background noise is taken out of | [Clean up a noisy input](../sound/clean-live-input.md) |

Two settings can be made only here: `dir` under `[library.uploads]`, the folder that uploads go to, and `bind` in a
receiver's part, the one IPv4 address it listens on.

### An example

```toml
version = 3
default_sink = "cpal:hdmi:CARD=PCH,DEV=0"
zones = ["http:kitchen"]
active_layout = "living-room"

[api]
bind = "0.0.0.0"
port = 8080

[processing]
volume_db = -6.0        # -80 is silent, 0 is full; a new setup has -20
loudness = "film_home"  # television, streaming_music, film_theatrical, film_home
drc = "music"           # speech, music, cinema
headroom_db = 3.0
binaural = false        # true for headphones
ears = "measured"       # whose ears headphones play for; or "own", or "model"
spread = "front"        # or "fill": stereo plays on every speaker

[processing.tone]       # bass, treble and equalizer, -12 to 12 dB
enabled = true
bass_db = 3.0
treble_db = 0.0
equalizer_db = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]  # 31 Hz to 16 kHz

[bass]
lfe_gain_db = 10.0

[[bass.speakers]]       # only those that aren't large with an 80 Hz crossover
speaker_id = "SL"
size = "small"
crossover_hz = 100.0

[layout]
name = "Living room"
based_on = "stereo"

[[layout.speakers]]
id = "FL"
name = "Front left"
label = "M+030"
kind = "full_range"     # or "subwoofer"
azimuth = -30.0         # degrees, to the right
elevation = 0.0
distance = 2.4          # metres
max_spl_db = 110.0
latency = 0.0

[[layout.speakers]]
id = "FR"
name = "Front right"
label = "M-030"
kind = "full_range"
azimuth = 30.0
elevation = 0.0
distance = 2.5
max_spl_db = 110.0
latency = 0.0

[[routes]]
speaker_id = "FL"
sink_id = "cpal:hdmi:CARD=PCH,DEV=0"
channel = 0             # counted from 0
trim_db = -2.0
delay_ms = 0.0

[[routes]]
speaker_id = "FR"
sink_id = "cpal:hdmi:CARD=PCH,DEV=0"
channel = 1
trim_db = 0.0
delay_ms = 0.3

[[routes.peq]]          # a cut or boost, such as calibration makes
freq_hz = 63.0
gain_db = -6.5
q = 4.0

[[saved_layouts]]
id = "living-room"

[saved_layouts.layout]
name = "Living room"
based_on = "stereo"

[[saved_layouts.layout.speakers]]
id = "FL"
label = "M+030"
azimuth = -30.0
distance = 2.4

[[saved_layouts.layout.speakers]]
id = "FR"
label = "M-030"
azimuth = 30.0
distance = 2.5

[[seats.saved]]         # where you sit when it isn't the main seat
id = "armchair"
name = "Armchair"
layout = "living-room"
right_m = -1.2          # metres from the main seat, to the right
front_m = 0.3           # and to the front

[queue]
current = "5bf4571a-85e0-40b6-b4e9-d3c64ff79774"
repeat = "all"          # or "one"; left out: off
shuffle = true          # the items are mixed
unshuffled = [          # their order from before that
  "9bcd12c4-9498-419e-9a98-2318488decb9",
  "5bf4571a-85e0-40b6-b4e9-d3c64ff79774",
  "c0a1f2c4-6a0e-4b0e-9d3b-4c1f0a7b2d11",
]

[[queue.items]]         # in the order they play; each has one of file, url and library
id = "5bf4571a-85e0-40b6-b4e9-d3c64ff79774"
file = "/home/you/Music/one.flac"

[[queue.items]]
id = "9bcd12c4-9498-419e-9a98-2318488decb9"
url = "https://radio.example/stream.mp3"
title = "Morning radio"

[[queue.items]]
id = "c0a1f2c4-6a0e-4b0e-9d3b-4c1f0a7b2d11"
library = "music/An Album/01 Song.flac"
title = "Song"

[[library.folders]]
id = "music"
name = "Music"
path = "/home/you/Music"

[library.uploads]
enabled = true
max_file_mb = 500
max_total_mb = 5000     # past this, the oldest are deleted
keep_days = 60          # 30 if left out; 0 keeps them

[receivers]
policy = "last_wins"    # or "keep_playing"

[receivers.dlna]
enabled = true
name = "Living room"
port = 49210

[receivers.airplay]
enabled = false

[receivers.snapcast]
enabled = true
server = "192.168.1.5"  # without it, the first one on the network

[receivers.sendspin]
enabled = false
unpaired_access = false # only paired servers may play

[mqtt]
broker = "homeassistant.local"
username = "audio-ninja"

[updates]
automatic = false

[[http_streams]]
name = "kitchen"
buffer_ms = 1000

[[dlna]]
udn = "RINCON_000E58A0B1C201400_MR"
name = "Kitchen"
location = "http://192.168.1.30:1400/xml/device_description.xml"
buffer_ms = 2000
format = "flac"         # flac, wav or l16; without it the daemon chooses

[[cast]]
id = "5f9ec1b3ed5979bb4530745bdbe1f4a0"
name = "Den"
address = "192.168.1.31:8009"
buffer_ms = 3000
format = "wav"          # wav or flac

[[codecs]]
sink_id = "rtp:living-left"
codec = "opus"

[auracast]
enabled = true
name = "Garden party"
quality = "high"          # or standard

[[outputs]]
sink_id = "cpal:JBL Flip 5"
bluetooth = true
use_as = "one_speaker"  # speakers, stereo_zone or one_speaker
latency_ms = 240

[[inputs]]
name = "USB Audio CODEC"
noise_reduction = "light"  # light or strong

[room_noise]
enabled = true
input_device = "USB Mic"  # without it, the system's default microphone
lift = "everything"       # everything or voices
most_db = 6.0             # 3 to 12

[anti_noise]
input_device = "USB Mic"  # without it, the system's default microphone
```

The daemon adds an `identity` to `[mqtt]` and to each receiver, by which other devices know it again, and `last_server`
to the Sendspin receiver. Leave those as they are.

### When something can't be restored

- **A device is missing.** The daemon plays on its default output instead and adds a warning. The wiring stays in the
  file, so it is back when the device is.
- **The file can't be read.** The daemon renames it to `daemon.toml.invalid`, starts with the defaults and adds a
  warning. Nothing is deleted.
- **A newer version wrote it.** The daemon leaves it as it is, and doesn't save changes until you update or move the
  file away.
- **It can't be written**, on a read-only disk for example. Your change still works until the daemon stops, and
  `audio-ninja config` shows the warning, as it does the others here.

Files of older versions are read as they are and written in the new format at the next change. Speakers keep their ids,
and so their wiring.

## Setting things up

Speakers are wired in the app under **Room**. On the command line, choose a layout, then say which output and channel
each speaker is on:

```bash
audio-ninja layout set 5.1
audio-ninja sinks list
audio-ninja routing set FL=null:8@0 FR=null:8@1 C=null:8@2 LFE=null:8@3 \
    SL=null:8@4,delay=3 SR=null:8@5,delay=3
```

`null:8` is an output with eight channels that makes no sound. Put the id of your own output, from `sinks list`, in its
place. Then check that a speaker is the one you think it is:

```bash
audio-ninja routing tone SL
audio-ninja routing tone-off
```

The tone comes from that speaker only. It needs playback to be paused or stopped.

- **[Preset layouts](../room/preset-layouts.mdx)** lists what `layout set` takes.
- **[Command line](command-line.md)** has every command.
