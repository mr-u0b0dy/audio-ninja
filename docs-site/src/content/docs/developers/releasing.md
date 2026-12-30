---
title: Release process
---

How a version of Audio Ninja would be published: a tag starts a workflow that builds the programs and puts them on a
GitHub release page.

:::caution[Status: never run]
There has been no release and no tag yet. The builds, the Linux packages and the checksums have run on a branch, but the
last step, which makes the release page, hasn't. Homebrew and an installer for Windows are planned: tasks F3 and F4 on
the [roadmap](../todo/index.md).
:::

## What you need

- The right to push tags to the repository. Pushing one publishes: there is no draft and no question in between.
- A green `main`.
- A trial run: open **Release** under **Actions** and use **Run workflow** on `main`. It builds everything a release has
  and stops before the release page. The files are in `release-files`, at the bottom of the run's page, for a week.

## 1. Set the version

Audio Ninja uses [semantic versioning](https://semver.org/). Write the new version in three files:

| File | What shows it |
|---|---|
| `Cargo.toml`, under `[workspace.package]` | The daemon, the API, the app, the command line, network speakers and DLNA |
| `crates/gui/tauri.conf.json` | The installers of the desktop window |
| `crates/daemon/openapi.yaml`, under `info` | The description of the API |

Then run `scripts/check-version.sh`, which says if they differ. A pull request fails while they do, and a release stops
before it builds anything if the tag has another version.

`Cargo.lock` isn't in the repository, so there is nothing to commit for it. It also means that the workflow takes the
newest allowed version of every library on the day it runs.

## 2. Close the changelog

In `CHANGELOG.md`, give the entries under **Unreleased** a heading of their own with the version and the date, such as
`## [0.2.0] - 2027-01-15`, and leave an empty **Unreleased** above it. Send both changes as a pull request like any
other and merge it.

Start the version's part with a text for people who want to use it: what it is, what was only tested in simulation, which
file is for which system, and how to start it. This becomes the text of the release page. The lists under `### Added`
and the other headings aren't on it, so link to them. `scripts/release-notes.sh 0.2.0` prints the text. A release stops
before it builds anything if its version has none.

## 3. Push the tag

The tag is a `v` and the version: `v0.2.0`. Put it on the merged commit of `main`:

```bash
git switch main
git pull
git tag -a v0.2.0 -m "Release v0.2.0"
git push origin v0.2.0
```

A version such as `0.2.0-rc.1` is published as a pre-release: people who look for the latest version don't get it.

`make tag` asks for the version, checks it, and makes the same tag, without pushing it.

## 4. Check the release

`.github/workflows/release.yml` starts by itself. It checks the licences and builds for each system below. It also
installs, uses, updates and removes the Linux packages on fresh systems. When all of that has passed, it puts the
files on a draft release, and makes the draft public once they are all there. If anything fails, nothing is published:
use **Re-run failed jobs** on the run's page, or fix the fault and release a new version.

The page should then have:

| System | File with the three programs |
|---|---|
| Linux, Intel and AMD | `audio-ninja-linux-x86_64.tar.gz` |
| Linux, ARM 64-bit | `audio-ninja-linux-aarch64.tar.gz` |
| macOS, Intel | `audio-ninja-macos-x86_64.tar.gz` |
| macOS, Apple silicon | `audio-ninja-macos-aarch64.tar.gz` |
| Windows, Intel and AMD | `audio-ninja-windows-x86_64.zip` |

- **The programs** are the daemon with the app inside, the command line and the network speaker. `LICENSE`, `NOTICE` and
  `THIRD-PARTY-LICENSES.txt` are with them.
- **The Linux packages** are there as `.deb` and `.rpm` for both processors: `audio-ninja`, `audio-ninja-desktop` and
  `audio-ninja-speaker`. For Arch Linux the same three are there as `.pkg.tar.zst`, for Intel and AMD only. They name
  "Audio Ninja Contributors" as the maintainer, without an address.
- **Once for all systems**: the three licence files, and `checksums.txt`, which covers every other file.

Everything for Linux is built on Debian 12, so it needs glibc 2.36 or newer. The desktop window is built for Linux only,
and nothing is signed.

Download the file for your own system, unpack it, start the daemon and open the app before you tell anybody.

## 5. Read the notes

Read the page as somebody who has never seen Audio Ninja: does every file it names exist, and does every command work? You
can edit the text on GitHub.

## The Linux packages

What goes into a package is in the `Cargo.toml` of its crate, under `package.metadata.deb` and
`package.metadata.generate-rpm`. The services and the scripts that run at installing and removing are in
`packaging/linux/`. `scripts/build-packages.sh` [makes them](../get-started/install.md#make-packages-for-linux).

A pull request that changes any of this runs **Linux packages**, which tests them on seven systems. With Docker you
can do the same for one:

```bash
scripts/build-packages.sh
scripts/build-packages.sh --no-build --version 0.0.1 --out target/old-packages
packaging/linux/test/run.sh ubuntu:24.04 target/old-packages target/packages
```

## Build it on your computer

`make release` builds the app, all programs and the desktop window for your own system, in `target/release/`. It needs
what [Install](../get-started/install.md) lists. `make licences` checks the licences and
writes the list of them.
