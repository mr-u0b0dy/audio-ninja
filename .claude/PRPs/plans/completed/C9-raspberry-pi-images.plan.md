# Plan: C9 Raspberry Pi images

- **Card**: C9 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/C9-raspberry-pi-images`

## Steps

1. `packaging/raspberry-pi/build.sh` changes the published Raspberry Pi OS Lite image on an ARM runner: our `.deb` in, what
   nobody needs out, no password for anybody, SSH off.
2. A small program in Python's standard library, which the system has already, reads `audio-ninja.toml` from the boot
   partition before the network starts, and does what it says. Pure parts have unit tests.
3. Without a network it opens a setup Wi-Fi with a password of its own and serves one page there.
4. The speaker image can keep its card read-only (`overlayroot`). The daemon image runs our user service in an account
   of its own, open to the network, with the code that other devices need.
5. `test/emulate.py` starts the finished image on QEMU's Raspberry Pi 3 with the Pi's own kernel, two simulated radios and
   a sound card that plays to nowhere, and sets it up and uses it as a person would.
6. A workflow of its own, called by CI only when these files change. Another one adds the images to a release that is
   already public, with the source code that the licences ask for.

## Not in C9

A real Pi and real sound boards (G2), a package repository, updates of Audio Ninja without SSH.
