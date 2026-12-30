---
title: Terminal screens
---

`audio-ninja tui` shows what the daemon is doing in seven screens of a terminal, and follows it live. A few keys play,
stop, calibrate and choose a device. For everything else, use the [app](../get-started/the-app.md) or the
[command line](command-line.md).

```bash
audio-ninja tui
```

For a daemon on another computer, add its address and [API token](configuration.md#remote-access-and-the-api-token):

```bash
audio-ninja --daemon http://192.168.1.20:8080 --token paste-the-token-here tui
```

## Keys

| Key | What it does |
|---|---|
| `→` or `n` | Next screen |
| `←` | Previous screen |
| `p` | Play, or pause what plays |
| `s` | Stop |
| `r` | Ask the daemon for everything again |
| `↓` or `j`, `↑` or `k` | On Input and Output: mark the next or the previous device |
| `Enter` | On Input and Output: use the marked device |
| `c` | On Calibration: [measure the speakers](../room/calibration.md) with the system's default microphone, or cancel a measurement |
| `a` | On Calibration: use the corrections that were measured |
| `q`, `Esc` or `Ctrl`+`C` | Quit |

The bottom line says what a key did, or why the daemon refused it, until you press the next one.

## Screens

| Screen | What it shows |
|---|---|
| Dashboard | The daemon's version and how long it had been running when you opened the screens, and whether something played |
| Speakers | Always empty. Network speakers are outputs: `audio-ninja sinks list` shows them |
| Layout | The layout in use, with each speaker's position |
| Transport | Title, artist and album, whether it plays, where it comes from, the position, and the last error |
| Input | The inputs of the daemon's computer, and the one that was chosen |
| Output | The sound cards of the daemon's computer, the one that was chosen, and the outputs that play now. `audio-ninja sinks list` shows network speakers too |
| Calibration | The state of a measurement and its results |

Dashboard, Layout and Calibration show the daemon's answers as they are, in JSON. The others are written out:

```text
┌Transport─────────────────────────────────────────────┐
││Playback Control                                     │
││Title:    song                                       │
││State:    Playing                                    │
││Source:   song.wav                                   │
││Position: 0:02 / 0:20                                │
```

The bottom line says `live` while the daemon sends its [events](../api/events.md). While it says `polling`, the
connection is broken, and Transport and Calibration are asked for every 2 seconds.

## If something is wrong

- **Dashboard says `Loading...`** → no daemon answers at that address, or it wants its token → start it, or give the
  right `--daemon` and `--token`.
- **Only Layout says `Loading...`** → no layout is set → `audio-ninja layout set 5.1`, for example.
- **Colours or lines look wrong** → the terminal doesn't say what it can do → try `TERM=xterm-256color audio-ninja tui`.
