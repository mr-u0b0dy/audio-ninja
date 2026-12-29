---
title: CLI Terminal User Interface (TUI)
---

The Audio Ninja CLI includes an interactive Terminal User Interface (TUI) built with **Ratatui 0.28**
for easy system control from the terminal.

## Quick Start

```bash
# Start the daemon (Terminal 1)
cargo run -p audio-ninja-daemon --release

# Launch the TUI (Terminal 2)
cargo run -p audio-ninja-cli --release -- tui

# Or use the binary
./target/release/audio-ninja tui
```

## Commands

Besides the TUI, every engine setting has a command. `--daemon <URL>` picks the daemon
(default `http://127.0.0.1:8080`), and `--token <TOKEN>` (or `AUDIO_NINJA_TOKEN`) gives
the API token a daemon on another computer asks for; `audio-ninja <command> --help`
explains each one.

| Command | What it does |
|---|---|
| `transport load-file <path>` (`--mix <id>` for an IAMF file with several mixes), `play`, `pause`, `stop`, `seek <frames>`, `status` | Playback |
| `transport load-input [--device D] [--rate R]` | Play a live input (line in, a microphone, or `--device system` for what the computer plays) instead of a file; then `transport play` |
| `layout set <preset>`, `layout get`, `layout presets` | Speaker layout (`stereo`, `5.1`, `7.1.4`, …) and the list of [presets](../room/preset-layouts.mdx) |
| `layout list`, `save <name>`, `new <preset> <name>`, `use <layout>`, `rename`, `delete`, `export <layout> [file]`, `import <file>` | [Saved layouts](../room/saved-layouts.md): keep several, switch between them, share them as files |
| `library list [path]`, `queue <path> [--play]`, `upload <file> [--queue] [--play]`, `delete <name>` | [Music library](../listen/music-library.md): browse and play what is on the daemon's computer, send it a file |
| `library folders`, `add <folder> [--name N]`, `remove <id>`, `rescan`, `uploads [--accept on\|off] [--max-file MB] [--max-total MB] [--keep-days N]` | The library's folders, and how uploads are kept |
| `sinks list` | Outputs that can be opened; `*` marks the default, `>` the open ones |
| `sinks default <sink>` | The sink auto routing plays to |
| `sinks use <sink> <speakers\|stereo-zone\|one-speaker\|auto>` | How an output of this computer is used, with `--bluetooth yes\|no\|auto` and `--latency <ms\|auto>`; see [Bluetooth speakers](../speakers/bluetooth.md) |
| `sinks codec <sink> <pcm\|flac\|opus>` | What a network speaker or Snapcast client is sent |
| `routing show` | Which speaker plays on which sink channel |
| `routing set SPEAKER=SINK@CHANNEL[,trim=DB][,delay=MS] ...` | Wire speakers by hand, replacing the current routes |
| `routing load <file.json>` | Routes from a file (a list, or saved `routing show --json`) |
| `routing auto` | Drop the routes: everything plays to the default sink |
| `routing tone <speaker>`, `routing tone-off` | 1 kHz test tone on one speaker |
| `processing show`, `processing set [--volume DB] [--loudness ...] [--drc ...] [--headroom DB] [--binaural BOOL] [--spread front\|fill]`, `processing off` | Volume (−80 silent … 0 full), loudness, DRC, headroom, binaural, and whether stereo fills the room. `set` changes only what you pass |
| `levels [--watch]` | Peak and RMS per speaker, with a bar |
| `latency` | Each sink's latency budget and the timeline error |
| `aes67` | The AES67 stream and its PTP clock; `--sdp` prints only the SDP for a receiver |
| `volume [DB]` | Show or set the playback volume: `volume -12`, `volume mute`, `volume 0` |
| `loudness FILE [--target T] [--json]` | A file's integrated loudness (BS.1770), loudest 400 ms and peak; works without a daemon |
| `config [--json]` | Where the setup is saved, what it holds, and any warnings |
| `token show [--file F]`, `token rotate` | The API token other devices need (read from this computer), or a new one that retires the old (see [Remote access](configuration.md#remote-access-and-the-api-token)) |
| `bass show [--json]`, `bass set [--small IDS\|all] [--large IDS\|all] [--crossover HZ] [--lfe-gain DB]` | [Bass management](../room/bass-management.md): which speakers are small, their crossover, and the LFE gain (0 when an AV receiver adds it) |
| `measure-sync generate`, `measure-sync analyze` | Click-track sync measurement; works without a daemon (see [Sync](../speakers/sync.md)) |

```bash
audio-ninja layout set 5.1
audio-ninja routing set FL=cpal:hdmi:CARD=PCH,DEV=0@0 FR=cpal:hdmi:CARD=PCH,DEV=0@1,trim=-1.5
audio-ninja levels --watch
```

Sink ids can contain colons and commas, so the channel follows the last `@`, and the
options come after the channel.

## Features

- **5 Interactive Screens**: Dashboard, Speakers, Layout, Transport, Calibration
- **Real-time Data**: Live daemon status and statistics
- **Keyboard Navigation**: Arrow keys, vim keybindings (hjkl), intuitive shortcuts
- **Professional UI**: Color-coded with cyan, green, yellow accents
- **Responsive**: 250ms event loop with immediate visual feedback

## Keyboard Controls

### Navigation

| Key | Action |
|-----|--------|
| `←` or `p` | Previous screen |
| `→` or `n` | Next screen |
| `↑` or `k` | Previous item |
| `↓` or `j` | Next item |

### Operations

| Key | Action |
|-----|--------|
| `r` | Refresh data |
| `d` | Discover speakers |
| `c` | Start calibration |
| `a` | Apply calibration |
| `p` | Play |
| `s` | Stop |

### Exit

| Key | Action |
|-----|--------|
| `q` or `Esc` | Quit |

## Screen Guide

### Dashboard

The main overview screen showing:

- **Daemon Status**: Current health, version, and uptime
- **Statistics**: System-wide metrics and audio information

### Speakers

Speaker management interface:

- List of connected speakers with details
- Speaker capabilities and status
- Network speakers join by themselves; `audio-ninja sinks list` shows them

### Layout

Speaker layout configuration:

- Current layout display (stereo, 5.1, 7.1, etc.)
- Available presets for quick setup
- Visual speaker configuration

### Transport

Playback control and monitoring:

- Current playback status
- Play, pause, and stop controls
- Stream timing information

### Calibration

Room calibration status and controls:

- Current calibration state
- Measurement and solving progress
- Apply calibration filters to speakers

## Advanced Usage

### Custom Daemon URL

```bash
# Connect to remote daemon (with its API token from `audio-ninja token show`)
audio-ninja --daemon http://192.168.1.100:8080 --token <token> tui

# Or use hostname
audio-ninja --daemon http://audio-server:8080 tui
```

### Color Scheme

- **Cyan**: Borders and screen titles
- **Green**: Section headers and emphasis
- **Yellow**: Highlights and keyboard hints
- **White**: Default text
- **Red**: Error messages

## Troubleshooting

### TUI Won't Start

**Problem**: Connection refused or daemon not found

**Solution**: Ensure daemon is running on the specified address:

```bash
# Terminal 1
cargo run -p audio-ninja-daemon --release

# Terminal 2 (after daemon starts)
audio-ninja tui
```

### Garbled Display

**Problem**: Terminal colors or characters look wrong

**Solution**:

- Ensure terminal supports 256 colors
- Try setting terminal type: `TERM=xterm-256color audio-ninja tui`
- Check terminal window is at least 80x24 characters

### Keyboard Not Responding

**Problem**: Keys don't seem to work

**Solution**:

- Press `[q]` to quit and restart
- Make sure no other programs are capturing input
- Try a different terminal emulator

## Performance

- **Memory**: ~5-10 MB
- **CPU**: <1% idle usage
- **Refresh Rate**: 60 FPS capable (100ms input poll)
- **Updates**: live from the daemon's [event stream](../api/events.md); the footer shows `live`, or
  `polling` (every 2 s) while the stream is down
- **Network**: Non-blocking async API calls

## Architecture

The TUI is built with three main components:

### App State (`app.rs`)

- Manages current screen and navigation
- Holds API response data
- Tracks user selection and error messages

### UI Rendering (`ui.rs`)

- Draws the interface using Ratatui widgets
- Manages layout and constraints
- Renders per-screen content

### Input Handler (`handler.rs`)

- Polls keyboard events asynchronously
- Processes keybindings
- Updates application state

## Future Enhancements

Potential additions for future versions:

- Latency graphs and visualizations
- Level metering displays
- Interactive speaker configuration
- Mouse support
- Settings/preferences panel
- Real-time daemon logging
- Custom theme support

## Development

### Building

```bash
# Build the CLI with TUI support
cargo build -p audio-ninja-cli --release

# Run tests
cargo test -p audio-ninja-cli
```

### Testing

The TUI state machine has comprehensive tests:

```bash
# Run CLI tests
cargo test -p audio-ninja-cli

# Run with daemon for integration testing
cargo run -p audio-ninja-daemon --release &
cargo test -p audio-ninja-cli --test e2e_daemon_cli
```

### Contributing

When extending the TUI:

1. Keep screen components in separate functions
2. Add keyboard hints to the footer help text
3. Follow the color scheme for consistency
4. Test on minimal terminal sizes (80x24)
5. Use async/await patterns for I/O
6. Document new shortcuts in this guide

## See Also

- [Installation](../get-started/install.md) - Setup guide
- [Quick Start](../get-started/quick-start.md) - Getting started
- [API Documentation](../api/reference.md) - REST API reference
