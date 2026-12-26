# Plan: J9 One app: the daemon serves the UI to browsers

**Card**: J9 in the [v0.2 roadmap](../../prds/v0.2-platform-roadmap.prd.md). The maintainer added on
2026-12-26: remove the old app completely, with no old and new app from then on.

1. **Daemon**: `build.rs` lists `crates/gui/ui/dist/` as `include_bytes!`; `ui.rs` serves it at `/`
   outside the token check, with a content security policy. No new dependency. A build without the UI
   compiles and serves a page that says so.
2. **Origin guard**: accept the daemon's own page (`Origin` equals `http://` + `Host`), only at IP
   addresses and local names, so DNS rebinding stays shut out.
3. **UI**: start from the daemon that served the page; say what to open for another daemon; Space plays
   and pauses.
4. **Remove** `crates/gui/public/`, the desktop shell's unused commands, `design-system.md`,
   `gui-phase2-tasks.md`, and old/new wording in docs, comments and the roadmap.
5. **Builds**: `make run-daemon`, `make install`, the nightly release build and the release workflow
   build the UI first.
