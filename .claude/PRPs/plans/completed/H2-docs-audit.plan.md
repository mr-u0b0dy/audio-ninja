# Plan: H2 last check of the docs

- **Card**: H2 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/H2-docs-audit`

The card's list of folders is from before H4 to H6 rebuilt the site. This goes by what is there now.

## Steps

1. Read every page under `docs-site/src/content/docs/`, the README, CONTRIBUTING, SECURITY and each crate's README, one
   after the other, and note what contradicts another page, the program, or what came after the page was written.
2. Run what can be run: each command, each option, the library's examples, and the answers of the API against
   `openapi.yaml`. Look up each button and message in the code.
3. Let a reader see which version something needs, in a way that stays true after the next release.
4. Fix the pages and `openapi.yaml`. Faults of the program go into the report.

## Not in H2

Changes to what the program does, the pictures in the README, a release.
