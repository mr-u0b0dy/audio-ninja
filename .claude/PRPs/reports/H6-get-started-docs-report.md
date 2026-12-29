# Report: H6 Get started, Home Assistant and the Android stub

- **Plan**: [H6-get-started-docs.plan.md](../plans/completed/H6-get-started-docs.plan.md)
- **Branch**: `feat/H6-get-started`
- **Status**: done for this section. H6 stays open in the plan until the other four are merged

## Pages

| Page | Kind | What happened |
|---|---|---|
| `get-started/index` | Overview | Reworded; "code" added to the words you meet |
| `get-started/install` | Get started | One command to build. Rewritten |
| `get-started/quick-start` | Get started | One path, through the app. The commands have a page of their own |
| `get-started/the-app` | Reference | Every view and control. The how-to parts moved out |
| `get-started/phone-and-other-computers` | How-to | New, from two sections of `the-app` |
| `get-started/from-the-command-line` | How-to | New, from the quick start |
| `home-assistant` | How-to | Only connecting, checking and who can control it |
| `home-assistant/media-player` | How-to | New, from `home-assistant` |
| `home-assistant/entities-and-topics` | Reference | New, from `home-assistant` |
| `android/index` | Planned | By the template |

## What was wrong

| Was | Found | Now |
|---|---|---|
| The packages to install | No Git. A fresh Ubuntu stops at `git clone` | Git is in the list |
| `cargo build`, then `make install` | Built the daemon and the command line twice | `make install` alone |
| "Node.js 22.12 or later" | Ubuntu 24.04's package is version 18, and the build stops with an error about `styleText` | Said so, with the error |
| "is `cmake` not installed?" and an OpenSSL sentence to look for | They are deep in the output | The crate's name in the first line of the error, as it really reads |
| "Choose the output … and a layout" | With PulseAudio, the output "default" says it has 32 channels, so the app offers 5.1 for two speakers | Pick Stereo, and why |
| Nothing about the volume | The daemon starts at 0 dB, full | Draw it down before the first file |
| "Open file, or drop a file on the page" to play | Dropping adds to the end of the queue and doesn't play | Said so |
| `levels` answer at −12 dB after `volume -20` | Not what it prints | Real output |
| Settings, in the app | The section to pair Sendspin players was missing | Added |
| MQTT `/underruns` is `None` while nothing plays | It is always a number | Corrected |

## Checked by running

- **Install and quick start on a clean Ubuntu 24.04** (a new root file system with a new user): Git, the packages,
  `make install` (3 min 12 s on 4 cores), then the first setup and a file in the desktop window, not in a browser. The
  tone of each speaker came out of its own channel only, and the file out of both, recorded from a virtual output. Rust
  and Node.js were copied in, because the cloud computer can't reach rustup.rs.
- **By a second reader**: an agent that had seen neither the code nor the other docs followed Install, Quick start and
  the command line page on another clean Ubuntu 24.04, and got to the sound (left tone −23 dB on the left only, right tone
  −23 dB on the right only, the file on both). It named six unclear spots, all fixed: the volume doesn't change the test
  tone, two tones in one block, the error that follows "Listening on", harmless ALSA messages, where Stereo is in the
  list, and the disk space with the desktop window
- **The errors** of a missing `libasound2-dev`, `libssl-dev` and CMake, and of Node.js 18
- **`cargo install`** of the desktop window and the speaker program
- **Remote access**: the code, a request without it, a page at an unknown name, a port in use
- **MQTT**: each topic and command, a wrong password, `mqtt off`, against Mosquitto 2.0

The app's own browser tests (`crates/gui/ui/e2e/`) cover the first setup and pairing a second device.

## Not checked

- macOS and Windows: nobody has followed the steps there. The Windows commands were read, not run
- Real speakers, a real phone
- Home Assistant itself: not run again. E1 did, and the code hasn't changed since

## Style guide

Each page has one kind, a status, steps with a check at the end, "symptom → cause → fix", and commands that were run.
The headings that other pages and old addresses use still exist, or lead to the right page.

## Found, not changed

- **5.1 on Linux comes out of the wrong speakers.** ALSA's 6-channel order is front, rear, centre, LFE, and the daemon
  sends front, centre, LFE, surround. Recorded from a PulseAudio output with a 5.1 channel map: C played on side left, LFE
  on side right, SL on the centre, SR on LFE. The first setup makes this wiring by itself. The quick start tells how to
  swap them
- The first setup suggests 5.1 on a stereo computer with PulseAudio or PipeWire, because ALSA's `default` device
  reports 32 channels (`suggest` in `crates/gui/ui/src/first-run/choices.ts`)
- The daemon says "Listening on" before it has the port, so with a port in use the error comes after the good news
  (`crates/daemon/src/main.rs`)
- The volume starts at full (0 dB) for a new setup
- `README.md` lists the packages without Git
- `crates/daemon/audio-ninja-daemon.service` has a placeholder address and can't write its setup (F1)

## Dependencies

None.
