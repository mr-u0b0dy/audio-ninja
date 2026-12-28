# Plan: H4 Docs site rebuild on Astro + Starlight

- **Card**: [H4](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/H4-docs-site`

## Goal

A static docs site that looks like the app, with every page carried over and no broken links. Structure,
homepage text and page bodies stay as they are: H5 and H6 change them.

## Design

- **Pages** move to `docs-site/src/content/docs/<same path>`, `README.md` becoming `index.md`. A script does it: the
  title goes to the frontmatter, `::: warning` becomes `:::caution`, links become file links.
- **Links stay links between files**, so they work on GitHub too. A Markdown plugin turns them into addresses, and links
  to other files of the repository into GitHub links. `starlight-links-validator` checks pages and headings.
- **Look**: `theme.css` imports the app's `tokens.css` and `fonts.css` and maps them onto Starlight's variables once
  for both themes. No colour is written in `docs-site/`.
- **Homepage**: a room plan drawn as the app draws 5.1.4, as plain SVG.
- **Old addresses**: `old-addresses.json`, made by comparing the two built sites, and a page at each address that goes on
  to the new one with the heading. Astro's `redirects` lose the heading, and the two generators name
  headings differently (`post-auth-token-rotate`, `post-authtokenrotate`).
- **CI**: the Docs Site job lints, builds and tests; it also runs when the app's colours or font change.

## Tests

- Migration: the words of every page compared between the two built sites.
- `docs-site/tests/`: axe on every page in both themes, phone width, search, an old address, Lighthouse.
