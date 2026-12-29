---
title: Terminal screens
---

`audio-ninja tui` shows what the daemon is doing in seven screens of a terminal, and follows it live. It only shows: to
change something, use the [app](../get-started/the-app.md) or the [command line](command-line.md).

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
| `←` or `p` | Previous screen |
| `q` or `Esc` | Quit |

:::caution[The other keys do nothing yet]
The screens name keys to play, stop, resume, refresh, calibrate and apply, and arrows to select. None of them works, and
`p` goes to the previous screen instead of playing.
:::

## Screens

| Screen | What it shows |
|---|---|
| Dashboard | The daemon's version and how long it had been running when you opened the screens, and whether something played |
| Speakers | Always empty. Network speakers are outputs: `audio-ninja sinks list` shows them |
| Layout | The layout in use, with each speaker's position |
| Transport | Title, artist and album, whether it plays, where it comes from, the position, and the last error |
| Input | Two example names, not your devices: use `audio-ninja input list` |
| Output | Three example names, not your devices: use `audio-ninja output list` or `audio-ninja sinks list` |
| Calibration | The state of a measurement and its results |

Dashboard, Layout and Calibration show the daemon's answers as they are, in JSON. Transport is written out:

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
