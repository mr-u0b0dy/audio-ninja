# Plan: H5 Docs site content revamp

- **Card**: [H5](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/H5-docs-content`

## Goal

A homepage that is true today, sections by what people want to do, a page for every planned feature, and a style guide
with templates. The bodies of the existing pages stay as they are: H6 rewrites them.

## Design

- **Folder = section** (`get-started/`, `listen/`, `room/`, `speakers/`, `sound/`, `android/`, `reference/`,
  `developers/`). A script moves each page, rewrites every link between files and in the READMEs, and adds the old
  address to `old-addresses.json`. What stays: `api/`, `design/` (a UI test reads the spec), `processing/iamf.md` (a
  core test and the 5 GB conformance job name it), `todo/` (H1) and `legal.md`.
- **Homepage**: every claim checked in the code or by running the daemon with a null output. What can't be shown goes.
  The top line is a plain description until Q4 is answered. The picture is the app's own end-to-end screenshot.
- **Planned features**: one page each, with the task's id and what to use until then, and a "Planned" badge in the sidebar.
- **Preset layouts**: the list is made from `crates/core/presets/layouts.toml` when the site is built.
- **Style guide**: `developers/writing-docs.md`; templates beside it as `_template-*.md`, which aren't pages.
- **Remove** pages that describe what doesn't exist, with a redirect.

## Tests

- Old addresses: the headings of every page of `main`'s site compared with where its address leads now.
- The site's own checks: links, lint, axe on every page in both themes, phone width, search, Lighthouse.
- Commands on the new pages run against a release build with `--output null`.
