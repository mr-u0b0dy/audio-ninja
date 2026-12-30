# Plan: F1 Linux packages

- **Card**: F1 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Goal**: somebody on Debian, Ubuntu or Fedora installs a package and has the daemon running, without building.

## Steps

1. App ID `io.github.mr-u0b0dy.audioninja` in `crates/gui/tauri.conf.json`. The window's folder is named after it, so the
   app moves the old one.
2. Three packages, so that a speaker computer or a server gets no GTK: `audio-ninja`, `audio-ninja-speaker`,
   `audio-ninja-desktop`. Contents in each crate's `Cargo.toml` (cargo-deb, cargo-generate-rpm).
3. Services in `packaging/linux/`: the daemon per person, the speaker for the system.
4. Install, update and removal scripts that keep what an administrator or a person turned off, and touch no home folder.
5. `packages.yml`: build on Debian 12, test in systemd containers with a virtual sound card. Called by CI and releases.
6. Release text from the changelog; versions with a hyphen are pre-releases.
7. Docs, changelog, roadmap.

## Not in scope

An apt or dnf repository, signing, AUR and Flatpak (F2), macOS and Windows (F3, F4), new artwork (M1).
