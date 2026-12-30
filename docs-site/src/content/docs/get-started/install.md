---
title: Install
---

You build Audio Ninja from its source code. That takes one command once a few tools are there. There is nothing to
download yet. On Linux you can [make packages](#make-packages-for-linux), which also set up a service. More ways to
install are planned: [roadmap](../todo/index.md) tasks F2 to F4.

:::caution[Status: tried by hand on Linux only]
These steps were followed on a fresh Ubuntu 24.04. Every change to the code is also built and tested on macOS and
Windows, but nobody has followed the steps there by hand yet.
:::

## What you need

- 2 GB of free disk space, or 3 GB with the [desktop window](#add-the-desktop-window). On a computer with four processor
  cores, building took 3 minutes, and the window 2 more
- **Git**
- **Rust** 1.88 or later. Install it from [rustup.rs](https://rustup.rs), then open a new terminal
- **Node.js** 22.12 or later, for the app. Get it from [nodejs.org](https://nodejs.org/en/download): the one in Ubuntu
  24.04 is too old
- **CMake** 3.16 or later and a C and C++ compiler

### Linux

On Ubuntu and Debian, this installs everything but Rust and Node.js:

```bash
sudo apt update
sudo apt install git build-essential cmake pkg-config libasound2-dev libssl-dev
```

### macOS

Apple's command line tools have Git and the compiler. CMake comes, for example, from [Homebrew](https://brew.sh):

```bash
xcode-select --install
brew install cmake
```

### Windows

- [Git](https://git-scm.com/downloads/win) and [CMake](https://cmake.org/download/)
- The [Build Tools for Visual Studio](https://visualstudio.microsoft.com/downloads/), with "Desktop development with C++"

## Build it

On Linux and macOS:

```bash
git clone https://github.com/mr-u0b0dy/audio-ninja.git
cd audio-ninja
make install
```

On Windows, which has no `make`:

```powershell
git clone https://github.com/mr-u0b0dy/audio-ninja.git
cd audio-ninja
npm --prefix crates/gui/ui ci
npm --prefix crates/gui/ui run build
cargo install --path crates/daemon
cargo install --path crates/cli
```

This builds the app first, then two programs with it, and puts them where Rust keeps its own, `~/.cargo/bin`:

- **`audio-ninja-daemon`** plays the music, and has the app inside.
- **`audio-ninja`** is the command line.

## Check it worked

```bash
audio-ninja --version
```

It prints the version, such as `audio-ninja 0.1.0`. Go on with the [quick start](quick-start.md).

## If something is wrong

A failed build names what it could not build near the end, after `failed to run custom build command for`:

- **`alsa-sys`** → the ALSA headers are missing → install `libasound2-dev`.
- **`openssl-sys`** → the OpenSSL headers are missing → install `libssl-dev`.
- **`audio-ninja-iamf-sys`** → CMake or the C compiler is missing → install it and open a new terminal.

Other problems:

- **`does not provide an export named 'styleText'`** → Node.js is too old → install 22.12 or later. `node --version`
  says which one you have.
- **`audio-ninja` isn't found after the build** → the terminal doesn't know Rust's folder yet → open a new one.
- **The page in the browser says that the daemon was built without the app** → the daemon was built by itself → build it
  again as above.

## Update it

The app [tells you](update.md) when a newer version is out.

Stop the daemon. Then get the newest code in the `audio-ninja` folder, and build again:

```bash
git pull
make install
```

On Windows, run the last four commands of [Build it](#build-it) again instead of `make install`. Your setup stays as it
is.

## Add the desktop window

You don't need it: the app is the same [in a browser](the-app.md#open-it). On Linux, a window of its own needs two more
packages:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev
```

Then, on every system, in the `audio-ninja` folder and after the build above:

```bash
cargo install --path crates/gui --features custom-protocol
```

`audio-ninja-gui` opens it, while the daemon runs.

## Add the speaker program

For a computer that should be a [network speaker](../speakers/network-speakers.md), such as a Raspberry Pi. This is all
that it needs, without Node.js or the build above:

```bash
cargo install --path crates/speaker
```

## Make packages for Linux

This makes the packages that a release will have: `.deb` for Debian and Ubuntu, `.rpm` for Fedora. It was tried on Ubuntu
24.04 and Debian 12. A package works on the system you made it on and on newer ones.

You need everything above, the desktop window's two packages included, and a few tools more:

```bash
sudo apt install dpkg-dev rpm libwebkit2gtk-4.1-dev libgtk-3-dev
cargo install --locked --features cli cargo-about
cargo install --locked cargo-deb cargo-generate-rpm
```

Then, in the `audio-ninja` folder:

```bash
scripts/build-packages.sh
```

They are in `target/packages/`:

| Package | What is in it |
|---|---|
| `audio-ninja` | The daemon with the app, its [service](background-service.md), and the command line |
| `audio-ninja-desktop` | The window of its own, with an entry in the menu |
| `audio-ninja-speaker` | The [network speaker](../speakers/network-speakers.md) program and its service, for another computer |

Install those you want by their file names:

```bash
sudo apt install ./target/packages/audio-ninja_*.deb            # Debian and Ubuntu
sudo dnf install ./target/packages/audio-ninja-[0-9]*.rpm       # Fedora
```

The programs go to `/usr/bin`. If you used `make install` before, remove that copy, or the terminal may find the old one:
`cargo uninstall audio-ninja-daemon audio-ninja-cli`. Your setup stays, because both keep it in the same place.

For Arch Linux, this makes packages from the `.deb` ones, on Arch or anywhere with Docker:

```bash
scripts/build-arch-packages.sh target/packages target/arch
sudo pacman -U target/arch/audio-ninja-[0-9]*.pkg.tar.zst       # On Arch
```

To update, get the newest code, make the packages again and install them the same way.

## Start it with the computer

On Linux, make and install [the packages](#make-packages-for-linux): they come with
[a service](background-service.md) for the daemon and one for a network speaker. On macOS and Windows there is no tested
way yet, so start the daemon yourself.
