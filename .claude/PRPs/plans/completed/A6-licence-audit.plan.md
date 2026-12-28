# Plan: A6 Licence and proprietary-code audit

**Card**: A6 in the [v0.2 roadmap](../../prds/v0.2-platform-roadmap.prd.md).

1. **Dependencies**: list every crate's and npm package's licence. Add `deny.toml` (cargo-deny: licences, bans,
   sources) and move the npm check next to it into one CI job, `Licences`, that `CI passed` needs.
2. **Copied code**: read what every module says about its origin, look for signs of copied code (notices, odd
   constants, tables), and compare the vendored C code with upstream. Credit or rewrite what isn't ours.
3. **Proprietary formats**: remove the plans to decode them, name rooms by their speakers only, keep the old
   name `atmos_7_1_4()` for one release.
4. **Assets**: record where each image, font and sound comes from in `assets/README.md`. What isn't recorded
   anywhere is a question for the maintainer.
5. **Notices**: complete `NOTICE`, and write every licence text into one file for release archives.
6. **Legal page** on the docs site: licence, formats, other companies' products, names.
