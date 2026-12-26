# Plan: J8 Health, Settings, First run

- **Card**: J8 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J8-health-settings-first-run`
- **Builds on**: J2 (store), J3 (shell, pairing), J4 (room plan), J6 (wiring), D3, D7, L2, C11

## Goal

See whether every output works, change what isn't about sound or the room, and get from a fresh
install to sound without the command line.

## What the daemon can and can't say

| In the mockups | Backend today | In the app |
|---|---|---|
| Latency, sync, dropouts per output | `active` in `GET /sinks`, which also looks for devices each time | A new `GET /sinks/active` without the search |
| CPU, memory, uptime | `GET /stats/daemon`; zeros off Linux | Shown when measured, else "—" with the reason |
| Network traffic, packets lost | `GET /stats/network` is an estimate from the speaker count | Not shown |
| Battery (C12), CPU per feature (N2) | None | Not shown |
| Allow control from this network | Start option or setup file only | Said, with how to change it |
| Pairing code | The API token; only "make a new one" in the API | Shown if this device has it; "New code" |
| QR code (K2), Home Assistant (E1), updates, licence list (A6), import setup | None | Not shown |

## Steps

1. **Claim**: J8 row `in-progress` with the branch, first commit.
2. **Daemon**: `GET /sinks/active` (additive), test, OpenAPI, reference.
3. **Health** (`src/views/health/`): `health.ts` (no React) makes rows and the summary from the
   wiring, the counters and the zones; the view reads the counters every 2 s while it is open.
4. **Settings** (`src/views/settings/`): one file per section: phones and other computers, outputs and
   inputs, receivers, music library, saved setup, about.
5. **First run** (`src/first-run/`, `#/first-run`): connect, speakers, hear it, play something.
   Opens by itself when the daemon has no layout, or when no daemon has ever answered; can be
   skipped, and opened again from Settings. `choices.ts` (no React) fits layouts to outputs and wires
   them.
6. **Tests first** for the plain TypeScript; component tests for loaded, empty, error, unavailable.
7. **Look at it** at three widths and both themes, against a real daemon.
8. **Docs**: GUI quick reference, `crates/gui/README.md`, CHANGELOG, PRD row, report.

## Calibrate or skip

The Calibrate screen is J7 and isn't built. "Hear it" plays a tone on each speaker and says that
calibration comes later, under Calibrate. J7 turns that into a link.
