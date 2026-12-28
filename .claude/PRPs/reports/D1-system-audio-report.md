# Report: D1 System-audio capture

- **Plan**: [D1-system-audio.plan.md](../plans/completed/D1-system-audio.plan.md)
- **Branch**: `feat/D1-system-audio`
- **Status**: built and tested in simulation / loopback only. Linux ran against real sound servers with
  virtual outputs; the Windows and macOS captures have only been compiled.

## What was built

- `crates/core/src/system_audio/`: the three captures, and `pulse.rs`, a small client of the sound
  server's protocol.
- `LiveInput::captures`, and `refuse_feedback` in the engine. A live input's error is now the status's
  `last_error`, which Health shows.
- `GET /input/system`; the device `system` for `load-input`; "Monitor of …" inputs in the list on Linux.
  `input/select` no longer needs the list to have been read first.
- The daemon ends on Ctrl+C and SIGTERM by itself, to remove its output.
- App: "Play the computer's sound" with what is left to do. The calibration no longer offers monitors as
  microphones. CLI: `input system`.

## "Done when" check

| Item | Evidence |
|---|---|
| Per-OS code compiles in CI | The Test job on Linux, macOS and Windows |
| Simulated tests | `system_audio::pulse::tests` (a sound server in the test), `system_audio::tests`, `test_live_input_never_plays_on_the_output_it_hears` |
| `guide/live-input.md` updated | "What the computer plays" |

## Tried by hand on Linux

PipeWire 1.0.5 with WirePlumber 0.4.17 in a virtual machine without sound hardware; a second virtual
output stood in for the speakers.

| Tried | Result |
|---|---|
| A 440 Hz tone played to "Audio Ninja", the daemon playing to the ALSA default | 440 Hz arrives at the speakers' output; no underrun, no overrun, no slipped frame |
| "Audio Ninja" as the default output, before and after the start | The daemon's own stream goes to the speakers' output |
| The output's volume at 50% | What is captured gets quieter |
| Daemon ended with SIGTERM and SIGINT | The output is gone, and the default is the speakers again |
| Daemon killed with SIGKILL | The output stays until the next start, which removes it |
| The monitor of the output the daemon plays on | The capture ends with an error that says why |
| Capture alone on PulseAudio 16.1 | Works; the first sound took about two seconds |

## Decisions and deviations

- **The default output isn't changed for the user.** They choose "Audio Ninja" in the sound settings, for
  everything or for one program. PipeWire remembers it for the next time.
- **"Monitor of …" was documented but never listed**: ALSA doesn't have it. It works now.
- **Windows captures the default output, which goes on playing.** Leaving our own sound out of it
  (process loopback, Windows 10 2004 and newer) would let both play on one output, but needs a capture of
  our own instead of cpal's.
- **Stereo** on Linux: with more channels, stereo programs would depend on how the server upmixes.

## Not tested

- Any real sound card, speaker or desktop program; Windows and macOS at run time; desktops with
  Flatpak or Snap programs; a sound server that restarts while it is captured.
- The daemon as a system service with its own user can't reach a desktop's sound server; the guide
  says so.

## Licensing

One new crate, on Linux only: `pulseaudio` 0.3.2 (MIT), with `enum-primitive-derive` (MIT),
`byteorder` (MIT or Unlicense) and `num-traits`, `mio`, `futures`, `bitflags` (MIT or Apache-2.0). It is a
Rust implementation of the protocol, with no PulseAudio (LGPL) code or library.
