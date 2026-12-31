# Plan: K1 Android app

- **Card**: K1 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/K1-android-app`

## Steps

1. A crate of its own, `crates/android`, with the Android project that the Tauri CLI makes. Empty on other systems, so that
   nothing else in the workspace needs the Android SDK.
2. The UI stays `crates/gui/ui`. What a phone lacks: a daemon of its own, downloads, tabs for links, bars in the app's
   colours. Those go through one small object, `phoneApp()`.
3. A daemon picker on top of Now playing on every phone, as in the mockup.
4. One build script for CI and people: an `.apk` and an `.aab`, signed with a public test key, with the licences inside.
5. A CI job that builds it and uses it on an emulator with Playwright, only for pull requests that change it, and nightly.
6. Docs: how to install the test build from a phone, building, the CI table.

## Not in K1

Finding daemons, the QR code and the Keystore (K2), media controls (K3), a real signing key and the stores (K6), new
artwork (M1).
