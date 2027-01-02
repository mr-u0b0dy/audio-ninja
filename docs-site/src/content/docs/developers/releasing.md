---
title: Release process
---

How a version of Audio Ninja is published: a tag starts a workflow that builds the programs and puts them on a
GitHub release page.

:::caution[Status: used for test versions only]
The first was 0.2.0-rc.1, on 31 December 2026. Homebrew and winget are planned: tasks F3 and F4 on the
[roadmap](../todo/index.md).
:::

## What you need

- The right to push tags to the repository. Pushing one publishes: there is no draft and no question in between.
- [The key of the Android app](#the-key-of-the-android-app) in GitHub's settings. Without it a release stops before it
  builds anything.
- A green `main`.
- A trial run: open **Release** under **Actions** and use **Run workflow** on `main`. It builds everything a release has
  and stops before the release page. The files are in `release-files`, at the bottom of the run's page, for a week. If
  the Android app among them is called `audio-ninja-android-trial.apk`, the key is missing.

## 1. Set the version

Audio Ninja uses [semantic versioning](https://semver.org/). Write the new version in these files:

| File | What shows it |
|---|---|
| `Cargo.toml`, under `[workspace.package]` | The daemon, the API, the app, the command line, network speakers and DLNA |
| `crates/gui/tauri.conf.json` | The installers of the desktop window |
| `crates/android/tauri.conf.json` | The Android app |
| `crates/daemon/openapi.yaml`, under `info` | The description of the API |
| `firmware/esp32-speaker/Cargo.toml` | The firmware for ESP32 boards |

Then run `scripts/check-version.sh`, which says if they differ. A pull request fails while they do, and a release stops
before it builds anything if the tag has another version.

`Cargo.lock` isn't in the repository, so there is nothing to commit for it. It also means that the workflow takes the
newest allowed version of every library on the day it runs.

## 2. Close the changelog

In `CHANGELOG.md`, give the entries under **Unreleased** a heading of their own with the version and the date, such as
`## [0.2.0] - 2027-01-15`, and leave an empty **Unreleased** above it. Send both changes as a pull request like any
other and merge it.

Start the version's part with a text for people who want to use it: what it is, what was only tested in simulation,
which file is for which system, and how to start it. This becomes the text of the release page. The lists under `###
Added` and the other headings aren't on it, so link to them. `scripts/release-notes.sh 0.2.0` prints the text. A
release stops before it builds anything if its version has none.

## 3. Push the tag

The tag is a `v` and the version: `v0.2.0`. Put it on the merged commit of `main`:

```bash
git switch main
git pull
git tag -a v0.2.0 -m "Release v0.2.0"
git push origin v0.2.0
```

A version such as `0.2.0-rc.1` is published as a pre-release: people who look for the latest version don't get it.

Without a computer, **Draft a new release** on GitHub makes the tag too. Paste the text yourself then, and tick
**Set as a pre-release** for a test version. That page is public at once, and gets its files when they are built.

`make tag` asks for the version, checks it, and makes the same tag, without pushing it.

## 4. Check the release

`.github/workflows/release.yml` starts by itself. It checks the licences and builds for each system below. It also
installs, uses, updates and removes the Linux packages on fresh systems, opens the Android app on an emulated phone,
and plays on emulated ESP32 boards.
When all of that has passed, it puts the
files on a draft release, and makes the draft public once they are all there. If anything fails, nothing is published:
use **Re-run failed jobs** on the run's page, or fix the fault and release a new version.

The page should then have:

| System | Installer |
|---|---|
| Windows, Intel and AMD | `audio-ninja-windows-x86_64-setup.exe` |
| macOS, Apple silicon and Intel | `audio-ninja-macos.pkg` |
| Android 10 or newer | `audio-ninja-android.apk` |
| Boards with an ESP32-S3 or the first ESP32 | `audio-ninja-speaker-esp32s3.bin`, `audio-ninja-speaker-esp32.bin` |

| System | File with the three programs |
|---|---|
| Linux, Intel and AMD | `audio-ninja-linux-x86_64.tar.gz` |
| Linux, ARM 64-bit | `audio-ninja-linux-aarch64.tar.gz` |
| macOS, Intel | `audio-ninja-macos-x86_64.tar.gz` |
| macOS, Apple silicon | `audio-ninja-macos-aarch64.tar.gz` |
| Windows, Intel and AMD | `audio-ninja-windows-x86_64.zip` |

- **The programs** are the daemon with the app inside, the command line and the network speaker. `LICENSE`, `NOTICE` and
  `THIRD-PARTY-LICENSES.txt` are with them.
- **The installers** have the app window too, and start the daemon at login.
- **The Linux packages** are there as `.deb` and `.rpm` for both processors: `audio-ninja`, `audio-ninja-desktop` and
  `audio-ninja-speaker`. For Arch Linux the same three are there as `.pkg.tar.zst`, for Intel and AMD only. They name
  "Audio Ninja Contributors" as the maintainer, without an address.
- **The firmware for ESP32 boards** has a list of licences of its own beside each file: `…-licences.txt`.
- **Once for all systems**: the three licence files, and `checksums.txt`, which covers every other file.

Everything for Linux is built on Debian 12, so it needs glibc 2.36 or newer. Only the Android app is signed.

Download the file for your own system, unpack it, start the daemon and open the app before you tell anybody.

## 5. Read the notes

Read the page as somebody who has never seen Audio Ninja: does every file it names exist, and does every command work?
You can edit the text on GitHub.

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

## The Windows and macOS installers

| | Windows | macOS |
|---|---|---|
| Made with | [Inno Setup](https://jrsoftware.org/isinfo.php), from `packaging/windows/audio-ninja.iss` | Apple's `pkgbuild` and `productbuild`, from `packaging/macos/` |
| By | `scripts/build-windows-installer.sh` | `scripts/build-macos-installer.sh` |
| Installs for | The person who runs it, without an administrator | Everybody, and asks for an administrator |
| Programs go to | `%LOCALAPPDATA%\Programs\Audio Ninja` | `/Applications/Audio Ninja.app`, with links in `/usr/local/bin` |
| Starts the daemon at login with | An entry under `Run` in the registry | `/Library/LaunchAgents` |

Both start it as `audio-ninja-gui --start-daemon`, which reads `daemon.env`, writes `daemon.log` and shows no window.
The Windows programs have Microsoft's C runtime built in, because not every Windows has it.

A pull request that changes any of this runs **Installers**. It installs, uses, updates and removes both on test
computers with `packaging/windows/test.ps1` and `packaging/macos/test.sh`. These delete the Audio Ninja setup of
whoever runs them, so don't use them on your own computer.

Nobody has signed them, so Windows and macOS warn whoever opens them. Signing needs a paid certificate for Windows and a
paid Apple developer account.

## The Raspberry Pi images

They come after the release, so they can't hold one up. When **Release** has passed for a tag,
`.github/workflows/raspberry-pi-release.yml` looks at the text of the release page. If that names
`audio-ninja-speaker-for-raspberry-pi.img.xz` or `audio-ninja-for-raspberry-pi.img.xz`, it takes the `.deb` files of
that release, builds [the images](../speakers/raspberry-pi.md) with them, tests them, and adds these files, about an
hour later:

| File | What it is |
|---|---|
| `audio-ninja-speaker-for-raspberry-pi.img.xz` | The speaker |
| `audio-ninja-for-raspberry-pi.img.xz` | The daemon with the app |
| `…-packages.txt`, one for each | What is in it, with versions |
| `audio-ninja-raspberry-pi-sources.tar` | The source code of all of that, which [the licences](../legal.md#the-images-for-raspberry-pi) ask for. Don't remove it while the images are there |
| `checksums-raspberry-pi.txt` | The checksums of these files |

So name the images in the text for the page, or leave them out. If the workflow fails, or for a release without them,
run **Raspberry Pi images of a release** by hand under **Actions**, with the tag.

**To try one before a release**, run **Raspberry Pi images** by hand. The images are at the bottom of the run's page
for a week. A pull request that changes `packaging/raspberry-pi/` builds and tests them too, without keeping them.

**How they are made**: `packaging/raspberry-pi/build.sh` takes Raspberry Pi OS Lite as Raspberry Pi publishes it,
checks its checksum, installs our package in it, and adds the files in `packaging/raspberry-pi/`. It needs a 64-bit
ARM computer with Debian or Ubuntu:

```bash
sudo packaging/raspberry-pi/build.sh speaker folder-with-the-debs folder-for-the-image
```

**How they are tested**: `packaging/raspberry-pi/test/test_setup.py` tests the setup program by itself.
`packaging/raspberry-pi/test/emulate.py` starts the finished image on an emulated Raspberry Pi 3 with the image's own
kernel, and does what a person would do: it joins the setup Wi-Fi as a phone, fills in the page, and waits for the
speaker at a daemon behind the simulated Wi-Fi. The emulator has no sound boards and none of the Pi's firmware, so
whether a board plays has to be tried on a real one.

**For a newer Raspberry Pi OS**, change the name and the checksum at the top of `build.sh`. The images also take every
update there is on the day they are built.

## The firmware for ESP32 boards

`.github/workflows/esp32.yml` builds [the firmware](../speakers/esp32.md) for both chips, a second time for Espressif's
emulator, and uses that with a real daemon: `firmware/esp32-speaker/test/emulate.py` sets it up over its page and plays
both formats. The emulator has no Wi-Fi and no I2S, so the radio, the sound and the speed of a real chip have to be
tried on a board.

- **When it runs**: for every release, and for a pull request that changes `firmware/`, `crates/proto/`,
  `crates/board-speaker/` or the vendored Opus. **To try one before a release**, run **ESP32 speaker** by hand under
  **Actions**. The files are at the bottom of the run's page for a week.
- **Fixed versions**: Espressif's Rust, ESP-IDF, QEMU and every library, in the workflow, in
  `firmware/esp32-speaker/.cargo/config.toml` and in its `Cargo.lock`. A new one can stop the build or need more memory
  than the board has, so change one at a time and look at the free memory that the test prints.

## The key of the Android app

Android installs an update only if the same key has signed it. The maintainer has that key, GitHub signs each release
with it, and nobody else gets it. You make it once, on your own computer.

### Make it

You need `keytool`, which comes with Java (`sudo apt install default-jdk-headless`, `sudo pacman -S jdk-openjdk` or
`sudo dnf install java-latest-openjdk-headless`), and [GitHub's `gh`](https://cli.github.com), signed in as the owner of
the repository. In the folder of the source code:

```bash
git switch main
git pull
scripts/make-android-key.sh
```

1. It asks for a password. Take a new one from your password manager and keep it there.
2. It writes the key to `~/audio-ninja-android-key/audio-ninja-android.p12` and waits. Copy that file to a second place,
   such as a USB stick, and press Enter.
3. It puts both into GitHub's settings, under **Environments → android-signing**. GitHub shows them to nobody again, not
   even to you.

To check it, make a trial run on `main`: `release-files` then has `audio-ninja-android.apk`.

### Keep it

- **Never put the key or the password** into the repository, a chat, an issue or a pull request.
- **If you lose the file or the password**, nobody can update the app. A new key works, but everyone has to remove the
  app, install it again and connect it again. GitHub goes on signing with its copy, but doesn't give it back.
- **If somebody else gets both**, they can make updates that phones accept. Tell people, delete both secrets on GitHub,
  move the old file out of the folder, and run the script again for a new key.
- **On a new computer**, put your copy into `~/audio-ninja-android-key/` and run the script again. It uses that one, and
  refuses to make a second key while GitHub has one.

### Who can use it

GitHub opens `android-signing` only for runs on `main` and on version tags. A pull request can't reach it, and neither
can another branch. Whoever may merge into `main` or push a tag could, so look closely at a pull request that changes
`.github/workflows/`, `scripts/sign-android.sh` or names `android-signing`. The job that signs runs no code of others:
the app is built before, without a signature.

### If the key is missing

The job **Key of the Android app** fails within a minute, and nothing is built or published. If you made the release on
GitHub's page, that page is public already and stays without files. Make the key, then press **Re-run failed jobs**.

A trial run goes on and signs the app with a key that it throws away. Don't install that one: no update fits it.

## Build it on your computer

`make release` builds the app, all programs and the desktop window for your own system, in `target/release/`. It needs
what [Install](../get-started/install.md) lists. `make licences` checks the licences and
writes the list of them.
