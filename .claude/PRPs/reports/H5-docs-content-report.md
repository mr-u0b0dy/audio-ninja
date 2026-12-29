# Report: H5 Docs site content revamp

- **Plan**: [H5-docs-content.plan.md](../plans/completed/H5-docs-content.plan.md)
- **Branch**: `feat/H5-docs-content`
- **Status**: built; checked in CI's Chromium

## What was built

- **Homepage**: what works today, what was tested, what it doesn't do, and where to go. A real screenshot of the app.
- **Sections by task**, closed in the sidebar until you are in one, each with an overview that says what every option was tested with. 36 pages moved.
- **15 pages for planned features** (tasks C7 to C10, C12, D5, K1 to K6, L6 to L9, N1, N2, N4), marked in the sidebar.
- **New pages**: wired speakers, HTTP API with commands that work, Reference, Developers.
- **Style guide and five templates**: `docs-site/src/content/docs/developers/`.
- **Rewritten**: Get started, Install and Quick start, because the homepage sends people there and some of their steps
  could not work.
- **85 old addresses** lead to their pages.

## Homepage claims

| Claim | Found | Now |
|---|---|---|
| "Wireless Immersive Audio Platform with IAMF Support" | A tagline; Q4 is open | A plain description |
| "VBAP, HOA (Ambisonics), and HRTF binaural rendering" | The player pans pairwise by position; `hoa.rs` is only a library; headphones use a spherical-head model, not measured HRTFs | "Each channel is placed where it belongs" |
| "Native RTP speakers, Snapcast, Sendspin and AES67 outputs kept in time by one clock" | True in tests, never measured in a room | Listed, with what was tested |
| "Automatic measurement … EQ filter generation" | True with a simulated microphone | Said so |
| "from 2.0 stereo through 9.1.6+" | 27 presets, mono to 22.2 | The number |
| "250+ tests", "comprehensive test coverage", "Performance benchmarks" | Out of date, and nothing a reader can use | Removed |
| "automated releases" | A workflow exists; no release or tag was ever made | "There is no release or installer yet" |
| "Production Ready" | Nobody has reported it on real speakers | Removed |
| "Optimized binaries (2-6 MB)" | 4.5 MB (speaker), 6.9 MB (command line), 17 MB (daemon with the app) on Linux x86_64 | Removed |
| "Automated deployment with systemd" | One untested service file, whose service couldn't save its setup | Removed; planned as F1 |
| "Zero-downtime firmware updates" | There is no code for it | Removed, with its page |
| "Full API documentation with examples" | Many examples called endpoints that don't exist | Replaced |
| "Regular security and performance updates", "Responsive issue tracking and support" | Promises nobody made | Removed |

## Removed pages

- `processing/firmware_update.md`: a design for something never built.
- `api/daemon_workflow.md`: options (`--state-dir`, `--log-level`), a setup file, zones with different music, Prometheus
  metrics and Docker files that never existed.
- `api/api_usage.md`: calls that answer 404 or 405, such as `POST /transport/start` and `POST /speakers`.
- `spatial/index.md` and `processing/index.md`: only lists of links.

## Left for H6

- `sound/vbap.md`, `sound/hoa.md`, `sound/comparison.md`, `sound/rendering.md`: feature lists and emoji ticks; not clear
  that the player doesn't use the HOA decoder.
- `developers/releasing.md`: lists other files than the workflow makes; a support policy and schedule nobody decided.
- `reference/command-line.md` and `reference/terminal-ui.md` say much of the same.
- `reference/configuration.md`, "Standard layouts": 9 of the 27.
- Status notes in the old form on the feature pages.
- Outside the site: `crates/daemon/README.md` links to files that don't exist and lists endpoints by hand.

## Decisions and deviations

- **The site isn't rebuilt when only `layouts.toml` or a screenshot changes**: that needs a change to `ci.yml`, which
  starts every job. The next change to the docs picks it up, and a feature's PR changes the docs anyway.
- **`processing/iamf.md` stays** in a folder of its own: moving it changes a core test and starts the 5 GB job.
- **Examples aren't run in CI yet.** The style guide asks to run them by hand.

## Dependencies and licences

`smol-toml` (BSD-3-Clause), already installed by Astro, is now named. It only runs when the site is built.

## Not checked

- Installing on macOS and Windows: the steps are from CI's setup and the old page. On Linux the build ran with the
  packages named.
- Real speakers, as everywhere.
