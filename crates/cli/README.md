# Audio Ninja CLI

Command-line interface for controlling the Audio Ninja daemon.

## Installation

```bash
cargo install --path crates/cli
```

Or build from source:

```bash
cargo build -p audio-ninja-cli --release
# Binary will be at: target/release/audio-ninja
```

## Usage

The CLI communicates with the Audio Ninja daemon via its REST API.

### Basic Commands

```bash
# Show daemon status
audio-ninja status

# Show daemon information
audio-ninja info

# Show system statistics
audio-ninja stats
```

### Speaker Management

```bash
# List all speakers
audio-ninja speaker list

# Show how network speakers join
audio-ninja speaker discover

# Get information about a specific speaker
audio-ninja speaker get <UUID>

# Remove a speaker
audio-ninja speaker remove <UUID>

# Show speaker statistics
audio-ninja speaker stats <UUID>
```

### Layout Configuration

```bash
# Show current layout
audio-ninja layout get

# Set layout from preset
audio-ninja layout set stereo
audio-ninja layout set 5.1
audio-ninja layout set 7.1

# All presets, by group
audio-ninja layout presets
```

### Transport Control

```bash
# Start playback
audio-ninja transport play

# Pause playback
audio-ninja transport pause

# Stop playback
audio-ninja transport stop

# Show transport status
audio-ninja transport status
```

### Calibration

```bash
# Start calibration
audio-ninja calibration start

# One sweep per speaker instead of three averaged ones
audio-ninja calibration start --repeats 1

# Show calibration status
audio-ninja calibration status

# Apply calibration results
audio-ninja calibration apply
```

## Configuration

### Daemon URL

By default, the CLI connects to `http://127.0.0.1:8080`. You can override this:

```bash
audio-ninja --daemon http://192.168.1.100:8080 status
```

Or set an environment variable:

```bash
export AUDIO_NINJA_DAEMON=http://192.168.1.100:8080
audio-ninja status
```

### API token

A daemon on another computer asks for its API token. Show it on the daemon computer,
then pass it with `--token` or `AUDIO_NINJA_TOKEN` (the TUI uses it too):

```bash
audio-ninja token show                 # on the daemon computer
audio-ninja --daemon http://192.168.1.100:8080 --token <token> status
export AUDIO_NINJA_TOKEN=<token>
audio-ninja token rotate               # make a new token; the old one stops working
```

For a daemon on this computer the CLI needs no token. If that daemon asks for one
(`--require-token-for-loopback`), the CLI reads it from the daemon's token file by itself.
It never sends that file's token to another computer.

## Examples

### Complete Workflow

```bash
# Check daemon status
audio-ninja status

# List the outputs, network speakers included
audio-ninja sinks list

# Set stereo layout
audio-ninja layout set stereo

# Start playback
audio-ninja transport play

# Check stats
audio-ninja stats
```

### Play from your phone

```bash
audio-ninja receivers enable dlna --name "Living room"   # music apps can find it
audio-ninja receivers enable airplay                     # AirPlay 1 speaker, unencrypted senders only
audio-ninja receivers enable snapcast --server 192.168.1.5  # play from a Snapcast server
audio-ninja receivers enable sendspin                   # Sendspin servers, such as Music Assistant
audio-ninja receivers pair                              # shows a code to type into the Sendspin server
audio-ninja receivers only-paired on                    # keep Sendspin servers that are not paired out
audio-ninja receivers list
audio-ninja receivers policy keep-playing                # or last-wins (default)
audio-ninja receivers disable dlna
```

### Sendspin players

```bash
audio-ninja sendspin list
audio-ninja sendspin pair Kitchen                       # asks for the code of the player
audio-ninja sendspin unpair Kitchen
```

### Home Assistant

```bash
audio-ninja mqtt connect homeassistant.local --username audio-ninja   # asks for the password
audio-ninja mqtt status
audio-ninja mqtt off                                     # also takes it out of Home Assistant
```

### Scripting

The CLI outputs JSON for easy parsing:

```bash
# Get number of online speakers
audio-ninja stats | jq '.online_speakers'

# List speaker names
audio-ninja speaker list | jq '.[].name'

# Check if transport is playing
audio-ninja transport status | jq '.state'
```

## Help

Use `--help` with any command for more information:

```bash
audio-ninja --help
audio-ninja speaker --help
audio-ninja transport --help
```

## Future Plans

### Phase 2: Enhanced TUI/Commands (5 weeks)
Expanding CLI capabilities to match the app:

- **I/O Management**: `audio-ninja input list/select`, `audio-ninja output list/select`
- **Advanced Transport**: File loading, streaming mode selection, progress tracking
- **Real-Time Stats**: Enhanced stats screen with latency, packet loss, sync metrics
- **Layout Visualization**: ASCII art layout preview in TUI
- **Calibration Control**: Sweep generation, IR analysis commands

See [Terminal screens](../../docs-site/src/content/docs/reference/terminal-ui.md) for interactive terminal UI design.

### Phase 3: Audio Backend Commands (3-4 months)
Phase 3 backend work will add new commands for:

- Device capability reporting (formats, sample rates, latencies)
- Backend selection (ALSA, PulseAudio, CoreAudio, etc.)
- Real-time audio metrics (CPU usage, buffer underruns)
- Codec/format testing and validation

All new commands will follow the existing CLI pattern with JSON output for scripting.
