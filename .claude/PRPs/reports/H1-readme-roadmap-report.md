# Report: H1 README + public roadmap rewrite

- **Plan**: [H1-readme-roadmap.plan.md](../plans/completed/H1-readme-roadmap.plan.md)
- **Branch**: `feat/H1-readme-roadmap`
- **Status**: done

## Done when

| Item | Evidence |
|---|---|
| Every README link resolves | Files checked in the repository; pages and headings of the site checked in the built site |
| The roadmap page matches the table | `npm run lint` in `docs-site/` compares them. Tried with a changed status and with an unknown item: it fails for both |

## Claims removed or corrected

| Was | Now |
|---|---|
| `./scripts/dev-setup.sh` installs everything | The script doesn't exist. `make run-daemon`, after a list of what to install |
| "500+ tests" | No number: there are over 1,100 Rust tests and the app's own, and any number goes stale |
| "Wireless immersive audio platform" | A plain description, until the maintainer picks a tagline (Q4) |
| "WAV/FLAC files" as the only files | Seven formats, radio, music folders and uploads |
| "Layouts 2.0 to 9.1.6+" | 27 presets, up to 22.2, and custom ones |
| Tested "against loopback and simulated devices", near the end | At the top, and per kind of speaker |
| Cast, DLNA, Sonos and Bluetooth as future work | Built, in stereo, never tried on a real device |
| Roadmap page: tracks A, C and D "Planned" | Their real statuses, item by item |
| Codecov badge | Removed: coverage runs nightly and says little to a reader |

`.github/copilot-instructions.md` told coding agents to write ALSA, PulseAudio and CoreAudio bindings that cpal
replaced, and called a firmware updater complete that never existed. Its backlog is gone; it points to the PRD. The
daemon's README linked to it and to four files that don't exist, and it and the CLI's README had "Future plans"
of the same kind. They link to the roadmap and to the site's pages.

## Checked by running

On Ubuntu with the README's packages: `make run-daemon` from a fresh clone, the page it serves, `audio-ninja status`,
the list of presets, and that the desktop app compiles with the two extra packages.

## Not checked

- The steps on macOS and Windows, and the first setup clicked through by hand. CI covers the app's first setup in a
  browser with simulated sound.

## Found, not changed

- `SECURITY.md` still says "[INSERT EMAIL ADDRESS]", so a security problem can't be reported. The README doesn't
  link to it until the maintainer fills that in.
- The installation guide describes a Docker image, but there is no `Dockerfile` in the root (H5, H6).
- The quick start shows `uptime_seconds`; the API answers `uptime_secs` (H2).

## Licensing

No new dependencies.
