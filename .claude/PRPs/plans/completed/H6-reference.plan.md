# Plan: H6 Reference section

- **Card**: [H6](../../prds/v0.2-platform-roadmap.prd.md), the Reference section (`reference/`, `api/`)
- **Branch**: `feat/H6-docs-reference`

## Goal

Reference pages that match the program and stay that way: what can be made from the code is, and the rest is checked
against a running daemon.

## Design

- **API reference**: `docs-site/scripts/api-reference.mjs` writes what `openapi.yaml` says about each endpoint (purpose,
  what to send, answers) under the endpoint's heading. Examples and the meaning of an answer's fields stay by hand below
  it. It fails if an endpoint has no heading, or a heading no endpoint. Part of the site's lint, as the roadmap is.
- **Command line and daemon options**: written by a unit test in each program from its `clap` definition, which also
  fails when the page differs. The site's job has no Rust, and a change to a command starts the Rust tests anyway.
- **Setup file**: there is no schema to make a page from. A test reads the page's example with the daemon's own types and
  fails on a name the daemon would ignore.
- **`openapi.yaml` isn't changed**: that is H2. Mistakes found go into the report.
- **Headings that other pages link to stay.**

## Tests

- Every endpoint called on a daemon with `--output null`, and its answer compared with `openapi.yaml`.
- The examples on the page compared with `openapi.yaml`.
- The commands on the pages run; the terminal screens opened in a terminal.
