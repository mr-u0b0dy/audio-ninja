# Plan: H1 README + public roadmap rewrite

## Summary
The README and the roadmap page say what Audio Ninja does today, what was only simulated and what comes next.

## Metadata
- **Complexity**: Small
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase H1
- **Branch**: `feat/H1-readme-roadmap`

## README
- Open with a plain description, no tagline (Q4 is open). Keep the banner (Q2 is open).
- Right under it: tested with simulated or virtual sound only, and no packages yet.
- What it plays, how it fits a room, which speakers it uses and how each kind was tested, what it doesn't do.
- One way to start, from source. Run every command of it.
- Link to pages by their address on the site: when H5 moves a page, its old address keeps working.

## Roadmap page
- Rows by what a user wants, written by hand, each with the codes of its items in the PRD.
- `docs-site/scripts/roadmap.mjs` fills in each row's status from the PRD's table, and stops if an item has no
  row. `npm run lint`, which the Docs Site job runs, fails when the page and the table differ.

## Stale instructions
`.github/copilot-instructions.md`, and the parts of crate READMEs that link to it: correct them or take them out.

## Checks
Every claim against the code, the docs pages and the phase reports. Every link. The site's build and lint.
