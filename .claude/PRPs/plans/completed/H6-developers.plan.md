# Plan: H6 Developers section

- **Card**: [H6](../../prds/v0.2-platform-roadmap.prd.md), the Developers section (`developers/`, `design/`)
- **Branch**: `feat/H6-docs-developers`

## Goal

Pages for people who work on Audio Ninja that describe the repository as it is.

## Design

- **Release process**: rewritten from `release.yml`, as a how-to with a status: it has never run.
- **UI spec**: stays the design, at the same path and with the same colour table, which a test reads. One new section
  says what isn't built, so the rest can stay a target.
- **Style guide**: which lists are generated, and that examples aren't run in CI.
- **`release.yml` isn't changed**: that is F1. Problems found go into the report.

## Tests

- The spec compared with the views, components and tokens of the app; the colour and contrast tests.
- `cargo check` for ARM Linux, the way the workflow builds.
- The site's lint and build, with every old address.
