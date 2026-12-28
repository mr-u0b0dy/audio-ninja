---
title: App Design
---

The app is one React and TypeScript project, `crates/gui/ui/`. The desktop app shows it in a window
(Tauri 2) and the daemon serves it to browsers.

- **[UI spec](ui-spec.md)**: colours, type, navigation, every view, the shared components and
  accessibility, with [mockups](../../../../public/design/mockups/index.html) of each screen.
- **[The App](../guide/gui-quick-reference.md)**: what each view does, for people who use it.
- **[`crates/gui/README.md`](https://github.com/mr-u0b0dy/audio-ninja/blob/main/crates/gui/README.md)**:
  how the code is laid out, and how to build, run and test it.

The colours are written in one place, `crates/gui/ui/src/styles/tokens.css`. A test checks that they
match the spec, and another that every pair of colours has enough contrast (WCAG AA).
