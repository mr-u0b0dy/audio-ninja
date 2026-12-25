# Report: J1 UI scaffold

- **Plan**: [J1-ui-scaffold.plan.md](../plans/completed/J1-ui-scaffold.plan.md)
- **Branch**: `feat/J1-ui-scaffold`
- **Status**: built; tested by Vitest and in a Tauri window on Linux (Xvfb), not on macOS or
  Windows desktops

## What was built

- `crates/gui/ui/`: Vite 8 + React 19 + TypeScript 6 (strict), ESLint 10 (typescript-eslint
  strict, react-hooks, react-refresh), Prettier, Vitest 5 + Testing Library + jsdom.
- `src/styles/tokens.css`: the spec's twelve colours for light and dark, type scale (13 to
  40 px, body 15 px, 16 px under 600 px), 4 px spacing, radii, border and focus widths.
  Light by default; `<html data-theme="light|dark">` picks one; otherwise
  `prefers-color-scheme` decides.
- `src/styles/fonts.css` + `src/assets/fonts/`: Schibsted Grotesk variable (weights 400 to
  900, Latin and Latin Extended woff2, 68 KB) with `OFL.txt`. No CDN.
- `src/theme/`: `applyTheme`, `loadTheme`, `saveTheme`, `ThemeProvider`, `useTheme`;
  `contrast.ts` (WCAG luminance and ratio); `usage.ts` (each token pair and its use).
- `src/App.tsx`: a placeholder page with the app name and a colour key (marks with `--ink`
  labels) until J3's shell.
- `scripts/check-licenses.mjs`: licence allowlist over `package-lock.json`.
- Tauri: `devUrl` `http://localhost:5173`, `frontendDist` `ui/dist`, `beforeDevCommand` /
  `beforeBuildCommand` in `ui/`, `devCsp` (adds Vite's inline refresh script and HMR
  websocket; the production CSP is unchanged), feature `custom-protocol`. `build.rs` writes
  a placeholder `ui/dist/index.html` with a cargo warning when the UI isn't built.
- `Makefile`: `ui`, `ui-check`, `ui-dev`, `run-gui-dev`; `dev` and `check` run the UI build
  and checks; `run-gui` and `release` build the UI first and embed it.
- CI: job `UI (<os>)` on Linux, macOS, Windows when `crates/gui/ui/` or `ci.yml` changes;
  `CI passed` counts it; Rust Lint skips UI-only changes.

## Tests

79 Vitest tests: tokens equal the spec's table (parsed from `ui-spec.md`) in both themes;
the system-dark copy equals the explicit dark copy; no raw colour outside `tokens.css`;
33 contrast checks by use in each theme; the LFE and button-text rules; theme functions and
provider; the placeholder page.

## Done when

| Item | Result |
|---|---|
| `npm test` and `npm run build` in CI on all three OSes | Passed on PR 70 (UI job, Linux, macOS, Windows) |
| Tauri dev window opens the scaffold | Yes on Linux under Xvfb, both `tauri dev` (Vite) and the embedded build (`--features custom-protocol`). Not opened on macOS or Windows |
| Contrast test of every token pair by use, both themes | Yes (`src/theme/contrast.test.ts`, pairs in `usage.ts`) |
| LFE label fixed without changing the token | `--lfe` is a mark-only colour in `usage.ts`; labels go in `--ink` beside the mark (the scaffold's key does this). The room plan that draws the label is J4 |
| Button text on dark `--live` uses `--ground` | Recorded in `usage.ts` and tested (`--ground` on `--live` 6.0:1; white 3.0:1 fails) |

## Decisions and deviations

- **npm licence check without A6**: A6's CI job doesn't exist yet, so the check is a
  script (`npm run licenses`) that the UI job runs on Linux. A6 can call it from its job.
  Shipped packages (react, react-dom, scheduler) must be MIT, ISC, Apache-2.0, BSD or 0BSD;
  build and test tools may also be MPL-2.0 (lightningcss), CC-BY-4.0 (caniuse-lite data),
  BlueOak-1.0.0, CC0-1.0 or Python-2.0.
- **No router yet**: the card allows one; nothing routes until J3, which adds it.
- **TypeScript 6.0, not 7**: typescript-eslint supports up to 6.0.
- **`--line` is not in the contrast test**: it draws dividers, plan walls and input borders
  at about 1.4:1 (spec values). Inputs are named by their labels, so it is treated as
  decorative. Worth a look by the maintainer if borders must identify controls on their own.
- **Dark `--live` on `--warn-bg` is 4.46:1**, so `--live` is checked there
  only as a mark (focus ring); buttons in attention rows are filled `--live` with `--ground`
  text.
- **The desktop app now opens the scaffold**, as the card asks (Tauri points at `ui/dist`).
  The old GUI in `crates/gui/public/` still runs in a browser (GUI quick reference has a
  notice) until J9 deletes it.
- **Window size**: `minWidth` 960 is unchanged; the spec's narrow layouts are J3's.

## Licences of new dependencies

All from npm, recorded in `package-lock.json` and checked by the script: react, react-dom
(MIT); vite, @vitejs/plugin-react, vitest, jsdom, @testing-library/react,
@testing-library/jest-dom, eslint, @eslint/js, typescript-eslint, eslint-plugin-react-hooks,
eslint-plugin-react-refresh, globals, prettier, @types/* (MIT); typescript (Apache-2.0).
Schibsted Grotesk font files: SIL OFL 1.1 (from @fontsource-variable/schibsted-grotesk
5.3.1, copied into the repository, not a package dependency).
