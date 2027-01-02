---
title: Command line
---

Every command of `audio-ninja`. The list below comes from the program, and `audio-ninja <command> --help` prints the
same.

```bash
audio-ninja layout set 5.1
audio-ninja transport load-file /home/you/Music/song.flac
audio-ninja transport play
audio-ninja volume -12
```

The commands go to the [daemon](../get-started/quick-start.md), which has to be running. It is looked for on the same
computer unless you say otherwise. A daemon on another computer needs its address and its
[API token](configuration.md#remote-access-and-the-api-token):

```bash
export AUDIO_NINJA_TOKEN=paste-the-token-here
audio-ninja --daemon http://192.168.1.20:8080 status
```

Three commands work without a daemon: `loudness`, `measure-sync` and `token show`.

In the lists, `<…>` has to be given and `[…]` can be left out. Commands use the API's words: a *sink* is an output, and
a *route* is a speaker's wiring to one of its channels. The number after the `@` is the channel, counted from 0:

```bash
audio-ninja routing set FL=null:8@0 FR=null:8@1,trim=-1.5
```

## All commands

<!-- From the program, by crates/cli/src/docs.rs -->
<!-- markdownlint-disable MD013 -->

These go before the command:

- `-d, --daemon <DAEMON>`: Daemon API URL. Default: `http://127.0.0.1:8080`
- `--token <TOKEN>`: API token, needed when the daemon is on another computer [default: the daemon's token file, for a daemon on this computer]. Also read from `AUDIO_NINJA_TOKEN`

### status

- **`status`**: Show daemon status

### info

- **`info`**: Show daemon information

### tui

- **`tui`**: Interactive terminal UI dashboard

### speaker

Speaker management.

- **`speaker list`**: List the speakers on the network
- **`speaker discover`**: Show how network speakers join
- **`speaker get <ID>`**: Show one speaker
  - `<ID>`: Its id, as in `speaker list`, such as rtp:kitchen
- **`speaker remove <ID>`**: Say how a speaker leaves the list
  - `<ID>`: Its id, as in `speaker list`
- **`speaker stats <ID>`**: Show how the output to a speaker is doing
  - `<ID>`: Its id, as in `speaker list`

### layout

Layout configuration.

- **`layout get`**: Show current layout
- **`layout set <PRESET>`**: Set layout from preset
  - `<PRESET>`: Layout preset (stereo, 5.1, …; see `layout presets`)
- **`layout list`**: List the saved layouts
  - `--json`: Print JSON instead of a table
- **`layout presets`**: List the ready-made layouts, by group
  - `--json`: Print JSON instead of tables
- **`layout save <NAME>`**: Save the layout in use under a name
- **`layout new <PRESET> <NAME>`**: Save a copy of a preset under a name, to change later
  - `<PRESET>`: Layout preset (stereo, 5.1, …; see `layout presets`)
- **`layout use <LAYOUT>`**: Switch to a saved layout (also while audio plays)
  - `<LAYOUT>`: Saved layout: its name or id
- **`layout rename <LAYOUT> <NAME>`**: Rename a saved layout (its id stays)
  - `<LAYOUT>`: Saved layout: its name or id
- **`layout delete <LAYOUT>`**: Delete a saved layout
  - `<LAYOUT>`: Saved layout: its name or id
- **`layout export <LAYOUT> [FILE]`**: Write a saved layout to a file, to share it
  - `<LAYOUT>`: Saved layout: its name or id
  - `[FILE]`: File to write (`-` for standard output) [default: the id and `.layout.json`]
- **`layout import <FILE>`**: Save the layout in an exported file

### transport

Transport control.

- **`transport play`**: Start playback
- **`transport pause`**: Pause playback
- **`transport stop`**: Stop playback
- **`transport status`**: Show transport status
- **`transport load-file <FILE_PATH>`**: Load audio file for playback
  - `<FILE_PATH>`: The file; a full path if the daemon is on another computer
  - `--mix <ID>`: IAMF files: the mix presentation to play (an id from the load response) instead of the one that fits your speakers best
- **`transport load-input`**: Play a live input (line in, a microphone, or what the computer plays) instead of a file; then `transport play`
  - `--device <DEVICE>`: An id from `input list` (input_N) or a device name, or `system` for what the computer plays; default: the selected input, else the system default
  - `--rate <RATE>`: Capture rate (default: 48000, else 44100)
- **`transport seek <FRAMES>`**: Jump to a position, in frames from the start
  - `<FRAMES>`: Position in frames (sample rate × seconds)
- **`transport mode <MODE>`**: Check what kind of thing is loaded: the mode follows it and can't be set
  - `<MODE>`: file, or stream for a live input, a web address or a receiver

### input

Input device management.

- **`input list`**: List all input devices
- **`input select <SOURCE_ID>`**: Select input source (system audio or external device)
  - `<SOURCE_ID>`: An id or name from `input list`; `system` is what the computer plays
- **`input status`**: Show current input status
- **`input system`**: Show whether what the computer plays can be captured, and how
- **`input noise <LEVEL>`**: Take background noise out of a microphone or line in
  - `<LEVEL>`: `light` takes out steady noise. `strong` leaves only voices: music goes too. One of `off`, `light`, `strong`
  - `--device <DEVICE>`: An id or name from `input list` [default: the input that plays]

### output

Output device management.

- **`output list`**: List all output devices
- **`output select <DEVICE_ID>`**: Select output device (speaker or headphones)
  - `<DEVICE_ID>`: An id from `output list`
- **`output status`**: Show current output status

### calibration

Calibration: measure the speakers with a microphone and correct them.

- **`calibration start`**: Measure every speaker with a microphone at the listening position
  - `--speakers <SPEAKERS>`: Speakers to measure, in order, comma separated (default: every speaker in the layout)
  - `--input <INPUT>`: Input device: an id from `input list` or a device name (default: the system's default input)
  - `--sweep-seconds <SWEEP_SECONDS>`: Length of each sweep, 1–10 s (default 3); longer is less noisy
  - `--level-db <LEVEL_DB>`: Sweep level in dBFS, −40 to −3 (default −12)
  - `--repeats <REPEATS>`: Sweeps of each speaker to average, 1–5 (default 3). From 3 on, one that a sudden noise spoils is left out
  - `--no-wait`: Return once the measurement has started instead of waiting for it
- **`calibration status`**: Show progress, or the results of the last measurement
  - `--json`: Print the daemon's JSON instead of a table
- **`calibration cancel`**: Stop a running measurement
- **`calibration apply`**: Write the measured delay, trim and EQ into the routes
- **`calibration export`**: Write the measured corrections as a CamillaDSP configuration
  - `--sink <SINK>`: Sink whose channels the configuration covers (default: the one with the most measured speakers)
  - `-o, --output <OUTPUT>`: File to write (default: standard output)

### positions

Find out where the speakers stand, after a calibration.

- **`positions show`**: Show what is known about where each speaker stands
  - `--json`: Print the daemon's JSON instead of a table
- **`positions distance <SPEAKER> <METRES>`**: Give the distance of one speaker, measured with a tape from the microphone at your seat; the others follow from it
  - `<SPEAKER>`: Speaker id
  - `<METRES>`: Metres to its front
- **`positions measure <PLACE>`**: Measure with the microphone at another place. Directions need two: right and front
  - `<PLACE>`: Where the microphone is, for somebody at the seat who looks to the front. One of `seat`, `right`, `front`, `left`, `back`
  - `--step <STEP>`: How far from the seat it is, in metres, 0.3–1 (default 0.5)
  - `--level-db <LEVEL_DB>`: Sweep level in dBFS (default: as in the calibration)
- **`positions apply`**: Move the speakers in the layout to where they were found
  - `--speakers <SPEAKERS>`: Only these speakers, comma separated (default: all that were found)
  - `--distances-only`: Keep the directions of the layout, and use only the distances
- **`positions undo`**: Move them back to where they were before `apply`

### stats

- **`stats`**: Show statistics

### measure-sync

Measure speaker sync acoustically with a click track (works offline).

- **`measure-sync generate <OUTPUT>`**: Write a click-track WAV in which each channel clicks in turn
  - `<OUTPUT>`: Output WAV file
  - `--channels <CHANNELS>`: Number of channels (speakers) in the track. Default: `2`
  - `--spacing-ms <SPACING_MS>`: Time between consecutive clicks, in ms; offsets must be under half. Default: `500`
  - `--rounds <ROUNDS>`: How many times each channel clicks. Default: `8`
  - `--rate <RATE>`: Sample rate of the track. Default: `48000`
- **`measure-sync analyze <RECORDING>`**: Report each channel's offset from channel 0 in a recording of the track
  - `<RECORDING>`: Recording WAV file (start recording before playback)
  - `--channels <CHANNELS>`: Number of channels (speakers) in the track. Default: `2`
  - `--spacing-ms <SPACING_MS>`: Time between consecutive clicks, in ms; offsets must be under half. Default: `500`
  - `--rounds <ROUNDS>`: How many times each channel clicks. Default: `8`
  - `--input-channel <INPUT_CHANNEL>`: Channel of the recording to analyse. Default: `0`
  - `--json`: Print JSON instead of a table

### sinks

Output sinks.

- **`sinks list`**: List the sinks that can be opened
  - `--json`: Print JSON instead of a table
- **`sinks default <SINK_ID>`**: Choose the sink auto routing plays to
  - `<SINK_ID>`: Sink id, e.g. `cpal:default` or `null:8`
- **`sinks codec <SINK_ID> <CODEC>`**: Choose what a network speaker or Snapcast client is sent. Opus takes about an eighth of the bandwidth of PCM, FLAC (Snapcast only) about two thirds without losing anything. Changing it restarts that speaker's stream.
  - `<SINK_ID>`: Sink id: `rtp:<speaker>` or `snapcast:<client>`
  - `<CODEC>`: pcm, flac or opus
- **`sinks use <SINK_ID> [USE_AS]`**: Choose how an output of this computer is used. A Bluetooth speaker plays a stereo mix of everything (a stereo zone), a little behind the room. As one speaker it can be wired to a single speaker of the layout instead: everything else then plays later to stay in time with it (about 200 ms), and its sync can wander. Any other output with two channels can be made a stereo zone too.
  - `<SINK_ID>`: Sink id, e.g. `cpal:JBL Flip 5`
  - `[USE_AS]`: speakers, stereo-zone, one-speaker, or auto. One of `speakers`, `stereo-zone`, `one-speaker`, `auto`
  - `--bluetooth <BLUETOOTH>`: Whether it is a Bluetooth output: yes, no, or auto (on Linux this cannot always be told). One of `yes`, `no`, `auto`
  - `--latency <LATENCY>`: Time in ms from sending it audio until it is heard, 0-350, or auto
  - `-y, --yes`: Don't ask before everything else is made to wait for it

### routing

Speaker-to-sink wiring, trims, delays and test tone.

- **`routing show`**: Show which speaker plays on which sink channel
  - `--json`: Print JSON instead of a table
- **`routing set <ROUTE>...`**: Wire speakers to sink channels, replacing the current routes. Each route is `SPEAKER=SINK@CHANNEL`, optionally followed by `,trim=DB` and `,delay=MS`, e.g. `FL=null:8@0,trim=-3,delay=1.5`.
- **`routing load <FILE>`**: Replace the routes with those in a JSON file (`[{"speaker_id": ...}]`)
- **`routing auto`**: Drop all routes: play to the default sink
- **`routing tone <SPEAKER_ID>`**: Play a test tone on one speaker: 1 kHz, or 50 Hz on a subwoofer
- **`routing tone-off`**: Stop the test tone

### dlna

DLNA/UPnP renderers (Sonos included) as stereo zones.

- **`dlna list`**: List the renderers the daemon has found
  - `--json`: Print JSON instead of a table
- **`dlna search`**: Search the network now (takes a few seconds)
- **`dlna add <RENDERER>`**: Play the whole layout on a renderer as a stereo zone
  - `<RENDERER>`: Renderer: its name, UDN or `dlna:<udn>` sink id
- **`dlna remove <RENDERER>`**: Take a renderer out of the stereo zones (it stops)
  - `<RENDERER>`: Renderer: its name, UDN or `dlna:<udn>` sink id
- **`dlna delay <RENDERER> <MS>`**: Set how much the renderer buffers, in ms: its delay behind the other outputs, beyond the 200 ms sent early
  - `<RENDERER>`: Renderer: its name, UDN or `dlna:<udn>` sink id
  - `<MS>`: Buffering in ms (0-30000)
- **`dlna format <RENDERER> <FORMAT>`**: Choose the stream format: flac, wav, l16 or auto
  - `<RENDERER>`: Renderer: its name, UDN or `dlna:<udn>` sink id
- **`dlna volume <RENDERER> [VOLUME]`**: Show or set the renderer's volume (0-100)
  - `<RENDERER>`: Renderer: its name, UDN or `dlna:<udn>` sink id

### cast

Google Cast speakers and speaker groups as stereo zones.

- **`cast list`**: List the devices and groups the daemon has found
  - `--json`: Print JSON instead of a table
- **`cast search`**: Listen for devices now (takes a few seconds)
- **`cast add <DEVICE>`**: Play the whole layout on a device as a stereo zone
  - `<DEVICE>`: Device: its name, its id or `cast:<id>`
- **`cast remove <DEVICE>`**: Take a device out of the stereo zones (it stops)
  - `<DEVICE>`: Device: its name, its id or `cast:<id>`
- **`cast start <DEVICE>`**: Play on a device in the zones again, after something else took it
  - `<DEVICE>`: Device: its name, its id or `cast:<id>`
- **`cast delay <DEVICE> <MS>`**: Set how much the device buffers, in ms: its delay behind the other outputs, beyond the 200 ms sent early
  - `<DEVICE>`: Device: its name, its id or `cast:<id>`
  - `<MS>`: Buffering in ms (0-30000)
- **`cast format <DEVICE> <FORMAT>`**: Choose the stream format: wav, flac or auto (wav)
  - `<DEVICE>`: Device: its name, its id or `cast:<id>`
- **`cast volume <DEVICE> [VOLUME]`**: Show or set the device's volume (0-100)
  - `<DEVICE>`: Device: its name, its id or `cast:<id>`

### receivers

Let phones, apps and music servers play to Audio Ninja (DLNA/UPnP, AirPlay 1, Snapcast, Sendspin).

- **`receivers list`**: List the receivers and who is sending
  - `--json`: Print JSON instead of a table
- **`receivers enable <RECEIVER>`**: Turn a receiver on: apps on the local network can then play to it
  - `<RECEIVER>`: Receiver: `dlna`, `airplay`, `snapcast` or `sendspin` (Music Assistant)
  - `--name <NAME>`: Name the apps show
  - `--port <PORT>`: Port it listens on; for `snapcast`, the server's port
  - `--server <SERVER>`: For `snapcast`: the server to play from, HOST or HOST:PORT [default: the first one found on the network]. "" looks for one again
- **`receivers disable <RECEIVER>`**: Turn a receiver off
  - `<RECEIVER>`: Receiver: `dlna`, `airplay`, `snapcast` or `sendspin`
- **`receivers policy <POLICY>`**: What happens when a sender starts while something is playing
  - `<POLICY>`: One of `last-wins`, `keep-playing`
- **`receivers pair`**: Pair a Sendspin server, such as Music Assistant, with this player. Start pairing in the server and choose the code; it is shown here. What servers play is silent meanwhile.
  - `--show-token`: Print the pairing token instead, for servers that take one. Whoever has it can pair at any time
- **`receivers only-paired <ONLY>`**: Let only paired Sendspin servers play, or any on the network again
  - `<ONLY>`: One of `on`, `off`
- **`receivers forget <SERVER>`**: Forget a paired Sendspin server
  - `<SERVER>`: The server: its name, or the start of its id

### sendspin

Sendspin players that Audio Ninja plays on, and pairing them.

- **`sendspin list`**: List the players, and whether they are paired
  - `--json`: Print JSON instead of a table
- **`sendspin pair <PLAYER>`**: Pair with a player, so that both know who the other is. The player shows or speaks a code, or has one printed on it: type it here when asked. With --pairing-token, no code is needed.
  - `<PLAYER>`: The player: its name, or the start of its id
  - `--pairing-token <TOKEN>`: The player's pairing token (it starts with SP:0)
- **`sendspin unpair <PLAYER>`**: Give up the pairing with a player
  - `<PLAYER>`: The player: its name, or the start of its id

### auracast

Broadcast to many Auracast speakers and earbuds at once (experimental, on Linux, in builds that have it).

- **`auracast status`**: Show whether the broadcast is on the air
  - `--json`: Print JSON
- **`auracast on`**: Broadcast, with the settings of last time unless you give others. The computer's own sound stops for a moment, and its Bluetooth too if it already broadcasts.
  - `--name <NAME>`: What speakers, earbuds and phones list it as, 4 to 32 characters
  - `--code`: Ask for a code that listeners have to enter, or read it from standard input when that is not a terminal: 4 to 16 letters without accents, digits or signs
  - `--no-code`: Let anyone near listen
  - `--quality <QUALITY>`: `high` for most speakers and earbuds, `standard` for hearing aids too. One of `high`, `standard`
- **`auracast off`**: End the broadcast. The computer's own sound and Bluetooth stop for a moment

### mqtt

Show Audio Ninja in Home Assistant, through an MQTT broker.

- **`mqtt status`**: Show the broker and whether the daemon is connected to it
  - `--json`: Print JSON
- **`mqtt connect <BROKER>`**: Connect to the MQTT broker that Home Assistant uses
  - `<BROKER>`: The broker, HOST or HOST:PORT [default port: 1883]
  - `-u, --username <USERNAME>`: User name at the broker. The password is asked for, or read from standard input when that is not a terminal
  - `--base-topic <TOPIC>`: What the topics start with [default: audio-ninja]. Two daemons on one broker need different ones
  - `--discovery-prefix <PREFIX>`: Home Assistant's discovery prefix [default: homeassistant]
- **`mqtt off`**: Disconnect, and take Audio Ninja out of Home Assistant

### library

Music on the daemon's computer, and files sent to it.

- **`library list [PATH]`**: List a library folder, an artist or an album, or the library's folders
  - `[PATH]`: Library path, like `music/An Album` (see the list above it), or the `artist:…` or `album:…` of a search
  - `--json`: Print JSON instead of a table
- **`library search <WORDS>...`**: Find artists, albums and tracks
  - `<WORDS>...`: What to look for: all of these words, or parts of them
  - `--limit <LIMIT>`: Most entries of each kind. Default: `20`
  - `--json`: Print JSON instead of a table
- **`library artists`**: List the artists in the library
  - `--json`: Print JSON instead of a table
- **`library albums`**: List the albums in the library
  - `--json`: Print JSON instead of a table
- **`library queue <PATH>`**: Add a track, or every track of a folder, album or artist, to the queue
  - `<PATH>`: Library path of a track or folder, or the `artist:…` or `album:…` of a search
  - `--play`: Play it now
- **`library upload <FILE>`**: Send an audio file from this computer to the daemon
  - `--queue`: Add it to the queue
  - `--play`: Add it to the queue and play it now
- **`library delete <NAME>`**: Delete an uploaded file
  - `<NAME>`: Its name in `library list uploads`
- **`library folders`**: Show the folders in the library, and the upload limits
  - `--json`: Print JSON
- **`library add <PATH>`**: Add a folder of the daemon's computer to the library
  - `<PATH>`: The folder; a full path if the daemon is on another computer
  - `--name <NAME>`: What to call it [default: the folder's name]
- **`library remove <ID>`**: Take a folder out of the library (its files stay)
  - `<ID>`: Its id in `library folders`
- **`library uploads`**: Change how uploads are kept
  - `--accept <ACCEPT>`: Accept uploads: `on` or `off`
  - `--max-file <MB>`: Largest file accepted, in MB
  - `--max-total <MB>`: Largest size of all uploads; the oldest are deleted to make room
  - `--keep-days <DAYS>`: Delete uploads after this many days; 0 keeps them
- **`library rescan`**: Read the tags of new and changed files now

### queue

What plays one after another, shuffle and repeat.

- **`queue list`**: Show what is in the queue, and whether it is shuffled or repeats
  - `--json`: Print JSON
- **`queue play [NUMBER]`**: Play the queue from its current item, or from another
  - `[NUMBER]`: The item's number in `queue list`
- **`queue next`**: Play the next item
- **`queue previous`**: Play the item before this one
- **`queue shuffle <STATE>`**: Mix what is still to come; `off` gives the queue its order back
  - `<STATE>`: One of `on`, `off`
- **`queue repeat <WHAT>`**: Play the whole queue again after its last item, or one item over and over
  - `<WHAT>`: One of `off`, `all`, `one`
- **`queue clear`**: Take everything out of the queue

### playlist

Save the queue as a playlist, and play it again.

- **`playlist list`**: Show the playlists
  - `--json`: Print JSON
- **`playlist show <PLAYLIST>`**: Show what is in a playlist
  - `<PLAYLIST>`: Its name or id
  - `--json`: Print JSON
- **`playlist save <NAME>`**: Save what is in the queue as a playlist
  - `--replace`: Take the place of the playlist that has this name already
  - `--empty`: Make an empty one, to add to
- **`playlist play <PLAYLIST>`**: Play a playlist in place of the queue
  - `<PLAYLIST>`: Its name or id
- **`playlist queue <PLAYLIST>`**: Add a playlist to the end of the queue
  - `<PLAYLIST>`: Its name or id
- **`playlist add <PLAYLIST> <WHAT>`**: Add a track, or every track of a folder, album or artist, to a playlist
  - `<PLAYLIST>`: Its name or id
  - `<WHAT>`: Library path of a track or folder, as in `library list`, the `artist:…` or `album:…` of a `library search`, or the web address of a radio station
- **`playlist remove <PLAYLIST> <NUMBER>`**: Take a track out of a playlist
  - `<PLAYLIST>`: Its name or id
  - `<NUMBER>`: The track's number in `playlist show`
- **`playlist rename <PLAYLIST> <NAME>`**: Give a playlist another name (its id stays)
  - `<PLAYLIST>`: Its name or id
- **`playlist delete <PLAYLIST>`**: Delete a playlist (the music stays)
  - `<PLAYLIST>`: Its name or id

### processing

Volume, loudness, DRC, headroom and binaural settings.

- **`processing show`**: Show the processing settings
- **`processing set`**: Change some settings; the others stay as they are
  - `--loudness <LOUDNESS>`: television, streaming_music, film_theatrical, film_home, a target in LUFS (e.g. -18), or off
  - `--drc <DRC>`: speech, music, cinema or off
  - `--headroom <HEADROOM>`: Limiter headroom below full scale, in dB
  - `--binaural <BINAURAL>`: Binaural downmix for headphones. One of `true`, `false`
  - `--ears <EARS>`: Whose ears headphones play for: measured (the ones included), own (from `processing ears`) or model (a formula, without ears). One of `measured`, `own`, `model`
  - `--volume <VOLUME>`: Playback volume in dB, -80 (silent) to 0 (full)
  - `--spread <SPREAD>`: Where stereo and mono play: front (front speakers only) or fill (every speaker). One of `front`, `fill`
- **`processing ears [FILE]`**: Show the ears that headphones can play for, or load your own. Your own come from a SOFA file, and are used from then on.
  - `[FILE]`: A SOFA file with measured ears
  - `--forget`: Forget the ears that you loaded
- **`processing off`**: Turn loudness, DRC and binaural off

### tone

Bass, treble and equalizer, to your taste.

- **`tone show`**: Show bass, treble and the equalizer
  - `--json`: Print JSON instead of a table
- **`tone set`**: Change some settings and turn the tone controls on; the others stay. All gains are in dB, from -12 to 12. Room correction stays as it is.
  - `--bass <DB>`: Gain of the lowest notes
  - `--treble <DB>`: Gain of the highest notes
  - `--band <HZ=DB>`: Equalizer bands, e.g. `62=3,1k=-2`: 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k or 16k
- **`tone on`**: Turn the tone controls on, as they were set
- **`tone off`**: Turn the tone controls off and keep the settings
- **`tone flat`**: Set bass, treble and the equalizer back to 0

### bass

Bass management: small speakers, crossovers and the LFE gain.

- **`bass show`**: Show which speakers are small, their crossovers and the subwoofers
  - `--json`: Print JSON instead of a table
- **`bass set`**: Change some settings; the others stay as they are. A subwoofer's level and delay are its route's: `routing set` takes them as `,trim=DB,delay=MS`, and calibration fills them in.
  - `--small <SMALL>`: Speakers whose bass goes to the subwoofers, e.g. `SL,SR`, or `all`
  - `--large <LARGE>`: Speakers that play their own bass, e.g. `FL,FR`, or `all`
  - `--crossover <CROSSOVER>`: Crossover in Hz, 40 to 250, for the speakers in --small, or without it for every small speaker
  - `--lfe-gain <LFE_GAIN>`: Gain of the LFE channel in dB, -20 to 15 (10 is standard; 0 when an AV receiver adds it)

### seat

Centre the sound on where you sit, and save seats.

- **`seat show`**: Show where the sound is centred, the saved seats, and what changes at this one
  - `--json`: Print JSON instead of a table
- **`seat here <RIGHT> [FRONT]`**: Centre the sound on a place, in metres from the main seat. The main seat is where the distances of your layout start, and where the microphone stood for the calibration.
  - `<RIGHT>`: To the right; negative to the left, e.g. -1.2
  - `[FRONT]`: Towards the front; negative to the back. Default: `0`
- **`seat use <SEAT>`**: Centre the sound on a saved seat, or on `main`
  - `<SEAT>`: Its name or id
- **`seat save <NAME>`**: Save the place where the sound is centred now
- **`seat remove <SEAT>`**: Remove a saved seat; the sound stays where it is
  - `<SEAT>`: Its name or id

### room-noise

Play louder while the room is noisy, by a microphone in it.

- **`room-noise show`**: Show the settings, how noisy the room is, and how much louder it plays
  - `--json`: Print JSON
- **`room-noise on`**: Listen to the room with a microphone, and play louder while it is noisy. Turn it on while the room is as quiet as it usually gets: louder noise than that is what counts. What isn't given stays as it is.
  - `--device <DEVICE>`: The microphone, by an id or name from `input list`; `default` for the system's
  - `--lift <LIFT>`: What gets louder: everything, or only the voices in it. One of `everything`, `voices`
  - `--most-db <MOST_DB>`: How much louder it may get, 3 to 12 dB
- **`room-noise off`**: Stop listening

### anti-noise

Less of a steady low hum at your seat, by playing its opposite (experimental, in builds that have it).

- **`anti-noise show`**: Show whether it has found a hum, and how much quieter that is
  - `--json`: Print JSON
- **`anti-noise on`**: Look for a hum with a microphone at your seat, and play its opposite. Only while nothing plays. It is off again whenever the daemon starts. If it is on, it starts afresh.
  - `--device <DEVICE>`: The microphone, by an id or name from `input list`; `default` for the system's
- **`anti-noise off`**: Stop it

### levels

- **`levels`**: Live levels per speaker (or per output channel)
  - `-w, --watch`: Keep refreshing until interrupted

### latency

- **`latency`**: Output latency budget and timeline error

### volume

- **`volume [DB]`**: Show or set the playback volume in dB (-80 is silent, 0 is full)
  - `[DB]`: New volume, e.g. -12; `mute` for silence. Omit to show it

### loudness

- **`loudness <FILE>`**: Measure a file's loudness (ITU-R BS.1770); works without a daemon
  - `<FILE>`: Audio file (WAV, FLAC, ...)
  - `--target <TARGET>`: Also show the gain to reach this target: television, streaming_music, film_theatrical, film_home or a LUFS value
  - `--json`: Print JSON

### aes67

- **`aes67`**: The AES67 stream, its PTP clock and SDP
  - `--json`: Print JSON
  - `--sdp`: Print only the SDP, to give to a receiver

### config

- **`config`**: The stored setup and where the daemon keeps it
  - `--json`: Print JSON

### updates

Whether a newer version is out, and how to get it.

- **`updates status`**: Show what the daemon knows, and how to update its computer
  - `--json`: Print JSON
- **`updates check`**: Ask GitHub now
  - `--json`: Print JSON
- **`updates on`**: Let the daemon ask GitHub once a day
- **`updates off`**: Stop that. `updates check` still works

### token

The API token other devices need to reach the daemon.

- **`token show`**: Print the API token other devices need (read from this computer)
  - `--file <FILE>`: Token file [default: next to the daemon's default setup file]
- **`token rotate`**: Make a new API token on the daemon; the old one stops working

<!-- markdownlint-enable MD013 -->
<!-- By hand from here -->

## More about them

- [Preset layouts](../room/preset-layouts.mdx), [saved layouts](../room/saved-layouts.md) and
  [wiring speakers](configuration.md#setting-things-up)
- [Bass management](../room/bass-management.md) and [calibration](../room/calibration.md)
- [Music library and uploads](../listen/music-library.md), [live input](../listen/live-input.md) and
  [music servers](../listen/music-servers.md)
- [Bluetooth](../speakers/bluetooth.md), [DLNA and Sonos](../speakers/dlna.md),
  [Google Cast](../speakers/google-cast.md) and [how speakers stay in time](../speakers/sync.md)
- [Home Assistant](../home-assistant.md)
- [Terminal screens](terminal-ui.md), which `audio-ninja tui` opens
