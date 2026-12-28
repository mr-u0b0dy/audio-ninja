# Report: H4 Docs site rebuild on Astro + Starlight

- **Plan**: [H4-docs-site.plan.md](../plans/completed/H4-docs-site.plan.md)
- **Branch**: `feat/H4-docs-site`
- **Status**: built and tested in CI's Chromium

## What was built

- **The site**: Astro 7 and Starlight in `docs-site/`, Pagefind search, light and dark. VuePress is gone.
- **Every page carried over**: a script compared the words of each page with the VuePress build. Only the two
  lists of pages that VuePress made by itself (`/spatial/`, `/processing/`) differ, in their order.
- **The app's look** from the app's own `tokens.css` and `fonts.css`; the homepage has a room plan.
- **44 old addresses** lead to their pages, with 107 renamed headings.
- **CI**: the Docs Site job stops a merge on a broken link, a Markdown lint error, an old address without a page or an
  accessibility problem.
- **Docs**: `docs-site/README.md` rewritten, references to the old paths updated.

## Against the card

- Tech, look, migration, CI: done. Edit links point at `main`.
- No VuePress files or packages: done.
- Lighthouse in CI, in both themes: accessibility 95 or more on three pages, and performance 95 or more on the
  homepage and one long page (Configuration). The API reference, several times longer than any other page, must
  reach 85. The tests serve the site compressed, as GitHub Pages does.
- WCAG AA: axe finds nothing on any page in either theme.
- Live components: not used. The room plan is plain SVG.

## Decisions and deviations

- **Links between files** instead of site addresses, so they work on GitHub and in an editor.
- **Text is as it was**, also where it isn't right: the homepage still promises more than is built (H5), and
  `firmware_update.md` describes something never built (H6). Only links that led nowhere were changed.
- **Mermaid diagrams** (6) show as code, as they did before.
- **Table padding (MD060)** isn't linted: it doesn't show on the page.
- **One axe finding is ignored**: Starlight's search button is named "Search" and also shows "Ctrl K".

## Can't be redirected

Five headings on two pages whose address stayed the same, because there the old address is the page itself. The
page opens at its top: `/api/#status-info-get`, `#layout-configuration`, `#transport-playback`, `#i-o-management` and
`/todo/#next-v0-2-platform`.

## Dependencies and licences

Tools that build and test the site; none ships with Audio Ninja. Astro, Starlight, starlight-links-validator and
markdownlint-cli2 are MIT; Playwright and Lighthouse Apache-2.0; axe MPL-2.0. Below them, `sharp`'s prebuilt libvips is
LGPL-3.0. On the pages: Starlight's scripts and Pagefind (MIT), Schibsted Grotesk (OFL, as in the app).

## Needs a human

- A look at the published site, and a screen reader.
- Branding: the header shows the current logo, there is no social preview image yet (M1).
