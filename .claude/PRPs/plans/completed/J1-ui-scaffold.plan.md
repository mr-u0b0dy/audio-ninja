# Plan: J1 UI scaffold

- **Card**: J1 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J1-ui-scaffold`
- **Design source**: `docs-site/src/design/ui-spec.md`

## Goal

A frontend project the J2 to J10 cards can build on: one React codebase for the desktop
app, the daemon-served web UI and Android, with the Daylight tokens, the bundled font and
tests that keep the colours honest.

## Steps

1. **Claim**: J1 row `in-progress` with the branch, first commit of the PR.
2. **Project** in `crates/gui/ui/`: Vite + React 19 + TypeScript (strict, plus
   `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`), `base: './'` so the build works
   under Tauri's protocol, the daemon (J9) and Android (K1).
3. **Tokens**: `src/styles/tokens.css`, the spec's twelve colours for light and dark, type
   scale, spacing, radii. Light is the default, `[data-theme]` picks one, otherwise
   `prefers-color-scheme` decides. No raw colours anywhere else.
4. **Font**: Schibsted Grotesk variable woff2 (Latin, Latin Extended) with `OFL.txt` in
   `src/assets/fonts/`, loaded by `@font-face` from the bundle.
5. **Theme**: `applyTheme`, `loadTheme`/`saveTheme` (localStorage, safe when blocked),
   `ThemeProvider` + `useTheme` (React context; J3 adds the switch).
6. **Tooling**: ESLint (flat config, typescript-eslint strict, react-hooks, react-refresh),
   Prettier, Vitest + Testing Library (jsdom).
7. **Tests**: tokens match the spec's table (parsed from `ui-spec.md`); both dark copies
   match; no raw colours outside `tokens.css`; contrast of every token pair by use
   (`usage.ts`): 4.5:1 text, 3:1 large text and marks; the LFE-label and button-text rules;
   theme store; the placeholder page.
8. **Licences**: `scripts/check-licenses.mjs` reads `package-lock.json`; shipped packages
   must be permissive, build tools may also be MPL-2.0, CC-BY-4.0, BlueOak.
9. **Tauri**: `devUrl` = Vite (5173), `frontendDist` = `ui/dist`, before-dev/build commands,
   a `devCsp` that allows Vite's HMR, a `custom-protocol` feature. `build.rs` writes a
   placeholder `ui/dist/index.html` when the UI isn't built, so `cargo` alone still compiles.
10. **make**: `ui`, `ui-check`, `ui-dev`, `run-gui-dev`; `dev` and `check` include the UI;
    `run-gui` and `release` build the UI and turn on `custom-protocol`.
11. **CI**: a `UI` job (tests and build on Linux, macOS, Windows; lint, format, licences on
    Linux) when `crates/gui/ui/` or the workflow changes; `CI passed` counts it; Rust lint
    skips UI-only changes.
12. **Docs**: CONTRIBUTING CI table, `crates/gui/README.md`, a notice on the GUI quick
    reference, CHANGELOG, PRD row, this plan and the report.

## Not in scope

App shell, routing and theme switch (J3); API client and store (J2); daemon serving the UI
(J9); A6's licence job (this card's check is a script A6 can call).
