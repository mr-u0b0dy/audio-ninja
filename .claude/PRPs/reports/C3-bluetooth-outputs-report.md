# Report: C3 Bluetooth and stereo-zone labelling for local outputs

- **Plan**: [C3-bluetooth-outputs.plan.md](../plans/completed/C3-bluetooth-outputs.plan.md)
- **Branch**: `feat/C3-bluetooth-outputs`
- **Status**: built and tested in simulation / loopback only. No Bluetooth speaker was used, on any
  system.

## What was built

- `crates/core/src/sink/local.rs` and `bluetooth.rs`; `local` in `SinkInfo`.
- `crates/daemon/src/audio_engine/outputs.rs`: `StartPlan`, `behind_ms`, the `wait` latency stage,
  `added_delay_ms`; `reopen_sink` for a changed setting.
- `crates/daemon/src/outputs.rs`: `POST /sinks/use`, `[[outputs]]`, restoring.
- CLI `sinks use` and labels in `sinks list`; the wiring form and zones in the Room view; the
  live drift, and how long the others wait, in Health (J8 merged meanwhile).
- `docs-site/src/guide/bluetooth.md`.

## Which systems recognise Bluetooth

| System | How | Checked |
|---|---|---|
| macOS | Core Audio's transport type (`blue`, `blea`) | Compiled, and run on CI machines without Bluetooth |
| Windows | The endpoint's enumerator (`BTHENUM`, `BTHHFENUM`, …) | The same |
| Linux, BlueALSA | The output's name | By name only |
| Linux, PipeWire or PulseAudio | Not possible: cpal only sees `default`, `pipewire` or `pulse` | The user marks it |

## Done when

| Item | Result |
|---|---|
| A zone receives the full downmix | `test_a_bluetooth_zone_plays_everything_a_little_behind`: 5.1 with a level per channel |
| One speaker raises the budget and delays the others | `test_the_room_waits_for_a_bluetooth_speaker` |
| GUI and CLI show the label and the warning | Room view tests; `sinks list`, `sinks use` |

## Decisions and deviations

- **Wiring from before is left out at start-up** if it goes to a Bluetooth output that is not one
  speaker, with a warning. The rest of the wiring plays, and the file keeps it.
- **The latency is assumed**: what the device reports if that is 100 ms or more, else 200 ms, or what
  the user sets (0 to 350 ms; the 500 ms rings have to hold it and the usual queue).
- **"Live drift" is what the device reports.** The radio link behind it is invisible to us, which is
  why the warning says that sync can wander.
- **A Bluetooth zone is not caught up**: it plays `behind_ms` late. Before, the engine would have tried
  to skip ahead.
- **One speaker plays on both sides** of a stereo speaker, and only one speaker can be wired to it.
- **The legacy GUI** (`crates/gui/public/`) is unchanged; J9 removes it.

## For later phases

- **Settings**: marking an output as Bluetooth or as a stereo zone by hand is in the API and the CLI
  only; "Outputs and inputs" in Settings could offer it (`POST /sinks/use`). This matters most on
  Linux with PipeWire.
- **C7 (LE Audio)**: `LocalOutput` is where a second kind of radio output fits.
- **C12**: `sinks[].local.bluetooth` says which outputs may have a battery.

## Not tested

Real Bluetooth speakers on any system: names, reported latency, how far sync wanders, what happens
when one is switched off while it plays.

## Licences

`windows` 0.54 (MIT OR Apache-2.0) becomes a direct dependency on Windows; cpal already brought in
that version.
