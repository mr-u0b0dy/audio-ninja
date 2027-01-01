---
title: Install
---

Download Audio Ninja, or build it from its source code. More ways to install are planned: [roadmap](../todo/index.md)
tasks F2 to F4.

:::caution[Status: a test version, tried by hand on Linux only]
The Linux packages were installed on fresh Debian, Ubuntu, Fedora and Arch systems. The installers for Windows and macOS
were only tested automatically: nobody has opened them by hand yet.
:::

## Download it

Each version is on the [releases page](https://github.com/mr-u0b0dy/audio-ninja/releases), with a table that says which
file is for your system.

- **Windows 10 or 11**: get the `-setup.exe` file and open it. Nobody has signed it, so Windows may say that it protected
  your PC: choose **More info**, then **Run anyway**. A PC with Smart App Control on refuses it.
- **macOS 13.3 or newer**: get the `.pkg` file and open it. Nobody has signed it, so macOS stops it the first time: choose
  **Open Anyway** in **System Settings**, under **Privacy & Security**.
- **Debian 12, Ubuntu 24.04, Fedora 44, or newer, and Arch**: get the `audio-ninja` package. In the folder with the file,
  install it:

  ```bash
  sudo apt install ./audio-ninja_*.deb                    # Debian and Ubuntu
  sudo dnf install ./audio-ninja-[0-9]*.rpm               # Fedora
  sudo pacman -U ./audio-ninja-[0-9]*.pkg.tar.zst         # Arch
  ```

- **A Raspberry Pi that does nothing else**: write [the image](../speakers/raspberry-pi.md) to its memory card.
- **Other Linux systems**: get the file with the three programs, unpack it, and start `./audio-ninja-daemon` in a
  terminal.
- **An Android phone or tablet**, to control one of these or to play along: get [the app](../android/index.md).

The installers and the packages set up the daemon to [run in the background](background-service.md) from each login on.
On Arch you [turn that on](background-service.md#start-it) yourself.

Go on with the [quick start](quick-start.md). Audio Ninja [tells you](update.md) when a newer version is
out.

## What you need to build it

- 2 GB of free disk space, or 3 GB with the [desktop window](#add-the-desktop-window). On a computer with four processor
  cores, building took 3 minutes, and the window 2 more
- **Git**
- **Rust** 1.97 or later. Install it from [rustup.rs](https://rustup.rs), then open a new terminal
- **Node.js** 22.12 or later, for the app. Get it from [nodejs.org](https://nodejs.org/en/download): the one in Ubuntu
  24.04 is too old
- **CMake** 3.16 or later and a C and C++ compiler

### Linux

On Ubuntu and Debian, this installs everything but Rust and Node.js:

```bash
sudo apt update
sudo apt install git build-essential cmake pkg-config libasound2-dev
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

It prints the version, such as `audio-ninja 0.2.0-rc.2`. Go on with the [quick start](quick-start.md).

## If something is wrong

A failed build names what it could not build near the end, after `failed to run custom build command for`:

- **`alsa-sys`** → the ALSA headers are missing → install `libasound2-dev`.
- **`audio-ninja-iamf-sys`** or **`aws-lc-sys`** → CMake or the C compiler is missing → install it and open a new terminal.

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

This makes the same packages as on the releases page: `.deb` for Debian and Ubuntu, `.rpm` for Fedora. It was tried on Ubuntu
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

The [Linux packages](#download-it) come with [a service](background-service.md) for the daemon and one for a network
speaker, and the installers for Windows and macOS [do the same](background-service.md#on-windows). On Windows and macOS,
a daemon that you built yourself is yours to start too.
