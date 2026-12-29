---
title: Install
---

You build Audio Ninja from source. Packages for Linux, macOS and Windows are planned:
[roadmap](../todo/index.md) tasks F1 to F4.

:::caution[Status: tested in simulation only]
Every change to the programs is built and tested on Linux, macOS and Windows, but on computers without sound hardware.
:::

## What you need

- **Rust** 1.88 or later, from [rustup.rs](https://rustup.rs)
- **CMake** 3.16 or later and a C compiler, for the IAMF decoder that is built in
- **Node.js** 22.12 or later, for the app. Without it you can still use the command line

### Linux

On Debian and Ubuntu:

```bash
sudo apt install build-essential cmake pkg-config libasound2-dev libssl-dev
```

The desktop window needs two more packages. The app in the browser doesn't:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev
```

### macOS

Install Apple's command line tools and CMake, for example with [Homebrew](https://brew.sh):

```bash
xcode-select --install
brew install cmake
```

### Windows

Install the Visual Studio C++ build tools and CMake. The commands below use `make`: without it, run the two lines
under [Without make](#without-make).

## Build it

```bash
git clone https://github.com/mr-u0b0dy/audio-ninja.git
cd audio-ninja
make ui
cargo build --release -p audio-ninja-daemon -p audio-ninja-cli -p audio-ninja-speaker
```

`make ui` builds the app, and the daemon then has it inside, so keep this order. The programs are in
`target/release/`: `audio-ninja-daemon`, `audio-ninja` and `audio-ninja-speaker`.

For the desktop window, run `make release` instead. It builds everything, `audio-ninja-gui` included.

### Without make

```bash
npm --prefix crates/gui/ui ci
npm --prefix crates/gui/ui run build
```

## Put it on your path

```bash
make install
```

This builds the daemon and the command line again and copies them to `~/.cargo/bin`, so that you can type `audio-ninja`
anywhere. The other pages write the commands that way. Without it, write `target/release/audio-ninja` in the source
folder.

## Check it worked

```bash
audio-ninja --version
```

It prints the version, such as `audio-ninja 0.1.0`. Go on with the [quick start](quick-start.md).

## If the build fails

- **"failed to run custom build command for `alsa-sys`"** → the ALSA headers are missing → install `libasound2-dev`.
- **"Could not find directory of OpenSSL installation"** → the OpenSSL headers are missing → install `libssl-dev`.
- **"is `cmake` not installed?"** → CMake is missing or not on the path → install it and open a new terminal.
- **The page in the browser says that the daemon was built without the app** → the daemon was built before the app → run
  `make ui`, then build the daemon again.

## Start it with the computer

There is no tested way yet. Service files for systemd come with the Linux packages (roadmap task F1). Until then, start
the daemon yourself.
