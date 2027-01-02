---
title: Developers
---

Audio Ninja is open source, and help is welcome: code, documentation, and above all trying it on real speakers and
telling us what happens.

- **[CONTRIBUTING.md](../../../../../CONTRIBUTING.md)**: how to build, test and send a change, and what CI checks.
- **[Write documentation](writing-docs.md)**: the style guide for these pages, with templates.
- **[Roadmap](../todo/index.md)**: what is planned. The full task cards are in the
  [plan](../../../../../.claude/PRPs/prds/v0.2-platform-roadmap.prd.md).
- **[App design](../design/index.md)**: how the app looks and behaves, and how that is checked.
- **[Release process](releasing.md)**: how a version is published.

## How the code is laid out

Audio Ninja is a Rust workspace with one web app in it.

| Folder | What is in it |
|---|---|
| `crates/core` | The engine: opening files, placing sound, processing, every kind of output, calibration |
| `crates/daemon` | The program that runs the engine. It has the HTTP API and serves the app |
| `crates/gui/ui` | The app, in React and TypeScript. The daemon and the desktop window show the same one |
| `crates/gui` | The desktop window (Tauri) |
| `crates/android` | The Android app (Tauri) |
| `crates/cli` | `audio-ninja`, the command line and its terminal screens |
| `crates/speaker` | `audio-ninja-speaker`, the network speaker program |
| `crates/proto` | What speakers and the daemon say to each other, and the clock |
| `crates/board-speaker` | What a speaker on a small board does, without the board |
| `firmware/esp32-speaker` | The firmware for ESP32 boards, outside the workspace: it has a compiler of its own |
| `crates/iamf`, `crates/iamf-sys` | IAMF decoding, around AOM's libiamf |
| `docs-site` | This site |

Sound takes this way through the daemon:

```text
a file, a stream, an input or a receiver
  → decoded to channels
  → compression, loudness, tone
  → placed on the speakers of your layout
  → limiter, volume, bass management, the correction of each speaker
  → each output, all following one clock
```

[What happens to the sound, in order](../sound/processing-order.md) has every step.

## How work is planned

Every planned feature is a task card in the plan, with an id such as `C7`. Coding agents do most of the work, one card
at a time. The rules they follow count for everyone:

- One card, one pull request, on a branch such as `feat/C7-le-audio`.
- A pull request merges only when CI is green and the branch is up to date. A change to the code is tested on Linux, macOS
  and Windows.
- The documentation, the changelog and the card's status change in the same pull request.
- Nothing claims to work on hardware that nobody has measured. It says "tested in simulation only" instead.
- No GPL code, copied or linked. Every new dependency's licence is checked.
- Each finished card leaves a plan and a report in
  [`.claude/PRPs`](https://github.com/mr-u0b0dy/audio-ninja/tree/main/.claude/PRPs).

You don't need a card to fix a bug or improve a page.
