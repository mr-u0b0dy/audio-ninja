---
title: App design
---

The app is a floor plan of your room on daylight paper: speakers are marks on it, and sound lights them up. It is one
React and TypeScript project, `crates/gui/ui/`. The daemon serves it to browsers, and the desktop window shows the same
one.

- **[UI spec](ui-spec.md)**: colours, type, navigation, every view, the shared parts and accessibility, and what of it
  isn't built yet.
- **[Mockups](../../../../public/design/mockups/index.html)**: the drawings that were approved in December 2026.
- **[Pictures of the real app](https://github.com/mr-u0b0dy/audio-ninja/tree/main/crates/gui/ui/e2e/screenshots)**: every
  screen on a desktop, a tablet and a phone. The app's own tests take and compare them.
- **[The app](../get-started/the-app.md)**: what each view does, for people who use it.
- **[`crates/gui/README.md`](../../../../../crates/gui/README.md)**: how the code is laid out, and how to build, run and
  test it.

## What is checked

| Rule | Check |
|---|---|
| The colours in the code are those in the spec | `tokens.test.ts` reads the table in the spec and `tokens.css`, the only file with colours |
| Text and marks can be told from their background, in both themes | `contrast.test.ts`, by WCAG AA |
| No serious accessibility fault on any screen | `accessibility.spec.ts` opens them in a browser, in both themes |
| No screen changes its look by accident | The pictures above, on every pull request that changes the app |

To change a colour, change the spec and `crates/gui/ui/src/styles/tokens.css` together. This site takes its colours from
the same file.
