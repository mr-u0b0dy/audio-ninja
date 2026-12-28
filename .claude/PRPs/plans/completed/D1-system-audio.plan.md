# Plan: D1 System-audio capture

## Summary
"Whatever the computer is playing" becomes a live input: `load-input` with the device `system`, and a
button in Sources. How it is captured depends on the system, and so does what the user has to do; the
daemon says both (`GET /input/system`), so the app and the CLI show the same words.

## Metadata
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase D1
- **Branch**: `feat/D1-system-audio`
- **Builds on**: the live input (`core::live`), J5 (Sources), C3 (Core Audio transport types)
- **Used by**: N2 (noise suppression on live inputs)

## Design
- `core::system_audio`: `status`, `open`, `monitors`, `clean_up`, `shut_down`; a module per system.
- **Linux**: cpal sees ALSA only, which has no monitors, so the sound server is asked itself, over its
  own socket (crate `pulseaudio`; PipeWire answers too). A `module-null-sink` called "Audio Ninja" is
  there while something captures it; the system default is left to the user. The server outlives us,
  so the output is removed by the last capture, on SIGTERM/Ctrl+C, and by the next start (its module
  names the process that made it).
- **Windows**: cpal opens the default output as an input, which is WASAPI loopback capture.
- **macOS**: a virtual device among the inputs, by name; aggregate devices by transport type, only as
  a hint, because one may be two microphones.
- **No feedback**: on Linux a capture hears of each new stream; ours are moved off our output, and a
  monitor that hears us ends with an error. Elsewhere the live input names the output it hears, and the
  engine refuses to play there, at load, at play and on a change of outputs.

## Tests
- A simulated sound server: capture, sharing, removal, stale outputs, another daemon's output, our own
  streams, monitors, the server going away. An ignored test for a real one.
- Engine: refusal in both orders; a capture's error in the status. API: the status. App: Sources.
