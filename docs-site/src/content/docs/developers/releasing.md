---
title: Release process
---

How a version of Audio Ninja would be published: a tag starts a workflow that builds the programs and puts them on a
GitHub release page.

:::caution[Status: never run]
There has been no release and no tag yet, so nobody has seen this workflow finish. Read
[what will probably go wrong](#what-will-probably-go-wrong) first. Packages such as `.deb`, Homebrew and an installer for
Windows are planned: tasks F1 to F4 on the [roadmap](../todo/index.md).
:::

## What you need

- The right to push tags to the repository. Pushing one publishes: there is no draft and no question in between.
- A green `main`. To also build the release programs on Linux, macOS and Windows, open **CI** under **Actions** and use
  **Run workflow**. That publishes nothing.

## 1. Set the version

Audio Ninja uses [semantic versioning](https://semver.org/). The version is written in five places, and nothing checks
that they agree:

| File | What shows it |
|---|---|
| `Cargo.toml`, under `[workspace.package]` | The daemon, the API, the app, the command line |
| `crates/core/Cargo.toml` | What network speakers tell the daemon, and what DLNA players see |
| `crates/gui/tauri.conf.json` | The installers of the desktop window |
| `crates/gui/ui/package.json` | Nothing yet |
| `crates/daemon/openapi.yaml`, under `info` | The description of the API |

`Cargo.lock` isn't in the repository, so there is nothing to commit for it. It also means that the workflow takes the
newest allowed version of every library on the day it runs.

## 2. Close the changelog

In `CHANGELOG.md`, give the entries under **Unreleased** a heading of their own with the version and the date, such as
`## [0.2.0] - 2027-01-15`, and leave an empty **Unreleased** above it. Send both changes as a pull request like any other
and merge it.

## 3. Push the tag

The tag is a `v` and the version: `v0.2.0`. Put it on the merged commit of `main`:

```bash
git switch main
git pull
git tag -a v0.2.0 -m "Release v0.2.0"
git push origin v0.2.0
```

`make tag` asks for the version and makes the same tag, without pushing it.

## 4. Check the release

`.github/workflows/release.yml` starts by itself. It checks the licences, builds for each system below, and adds the
files to the release page as each build finishes.

| System | Name in the files | All three programs in one file |
|---|---|---|
| Linux, Intel and AMD | `linux-x86_64` | `audio-ninja-linux-x86_64.tar.gz` |
| Linux, ARM 64-bit | `linux-aarch64` | `audio-ninja-linux-aarch64.tar.gz` |
| macOS, Intel | `macos-x86_64` | `audio-ninja-macos-x86_64.tar.gz` |
| macOS, Apple silicon | `macos-aarch64` | `audio-ninja-macos-aarch64.tar.gz` |
| Windows, Intel and AMD | `windows-x86_64` | `audio-ninja-windows-x86_64.zip` |

For each system the page should then have:

- the packed file, which also holds `LICENSE`, `NOTICE` and `THIRD-PARTY-LICENSES.txt`
- the daemon, with the app inside, such as `audio-ninja-daemon-audio-ninja-linux-x86_64`
- the command line, such as `audio-ninja-cli-audio-ninja-linux-x86_64`
- the network speaker program, such as `audio-ninja-speaker-audio-ninja-linux-x86_64`

On Windows the single programs end in `.exe`. When every build has passed, `checksums.txt` and the three licence files
join them. The desktop window isn't built, and nothing is signed.

Download the file for your own system, unpack it, start the daemon and open the app before you tell anybody. The
programs keep their long names after unpacking.

## 5. Write the notes

The workflow leaves the text of the release empty. Edit the release on GitHub: what is new, what stops working the old
way, and what was only tested in simulation. The changelog has the facts.

## What will probably go wrong

Found by reading the workflow and trying parts of it, not by running it:

- **Linux ARM 64-bit doesn't build.** The workflow builds it on an Intel computer, but has no ARM version of the ALSA
  and OpenSSL libraries and doesn't say which linker to use. Trying the same build stops at
  `pkg-config has not been configured to support cross-compilation`.
- **Then `checksums.txt` is missing too**, because that step waits for all five builds to pass.
- **The macOS builds install packages that they don't need** (`gtk4`, `libsoup`, `webkit2gtk`). If Homebrew can't
  install one of them, both builds stop there. The tests on macOS install none of them and pass.
- **Run workflow on a branch goes wrong**: the workflow takes the version from the tag, and a branch has none. Use it
  only with a tag chosen, to repeat a release.

## Build it on your computer

`make release` builds the app, all programs and the desktop window for your own system, in `target/release/`. It needs
what [Install](../get-started/install.md) lists. `make licences` checks the licences and
writes the list of them.
