# Report: F1 Linux packages

- **Plan**: [F1-linux-packages.plan.md](../plans/completed/F1-linux-packages.plan.md)
- **Branch**: `feat/F1-linux-packages`
- **Status**: built and tested in CI with a virtual sound card. No tag was pushed and nothing is published

## What was built

| Package | Installs |
|---|---|
| `audio-ninja` | `audio-ninja-daemon` and `audio-ninja` in `/usr/bin`, the user service, a small helper for the package scripts in `/usr/lib/audio-ninja` |
| `audio-ninja-speaker` | `audio-ninja-speaker`, a system service, `/etc/default/audio-ninja-speaker` |
| `audio-ninja-desktop` | `audio-ninja-gui`, a menu entry and icons named after the app ID |

Each has `LICENSE` (as `copyright` in a `.deb`), `NOTICE` and `THIRD-PARTY-LICENSES.txt`.

- **CI**: "Linux packages" runs on pull requests that change the packaging, nightly, and in the release workflow, there for
  ARM too.
- **Release**: the packages are on the list of files, the text comes from `CHANGELOG.md`, `v0.2.0-rc.1` is a pre-release.

## What was tested

In a container with systemd, one person logged in and a virtual sound card, on Debian 12 and 13, Ubuntu 24.04 and 26.04,
Fedora 44 and 45: install, the service answers and has the app, a 1 kHz tone arrives at the sound card, the speaker service
finds the daemon, update (both programs restart, setup unchanged), the next login, services that were turned off stay off, the
window opens and takes over the old app ID's data, removal, install again, purge.

By hand on Ubuntu 24.04: a second person whose service finds the port taken, root's session (skipped), and the move from
the old service for the whole system.

Not tested: a real sound card, a real desktop session, a Raspberry Pi. The older version in the update test has the same
programs with a lower version, because there never was another package.

## Decisions

- **The service starts for everyone who logs in**, as PipeWire's does. Only one of two people logged in at once gets the
  port; the other's gives up after five tries.
- **The system service of the daemon is gone.** It couldn't see music in `/home` or play through a session's PipeWire. A
  person's service with `loginctl enable-linger` covers a computer without a screen. The docs say how to move.
- **Built on Debian 12** (glibc 2.36): a build on Ubuntu 24.04 needs glibc 2.39 and wouldn't install there.
- **Library dependencies are found by the tools**, not written down. Debian 13 and Ubuntu renamed some libraries (`t64`),
  and those carry the old names too.
- **Maintainer**: "Audio Ninja Contributors", as in `Cargo.toml`, without an address.
- **Removing keeps every person's setup**, purge too, and says where it is.
- `tauri.conf.json` no longer makes a `.deb` of its own: it would have the same name as the daemon's package.

## Found on the way

- **A second release run failed on Windows**: the zip of the first one came back with the cache of `target/`. A trial on
  `main` would have broken the release after it. Fixed.
- **Some Fedora systems leave out documentation**, and our licences with it. The `.rpm` has them in `/usr/share/licenses`.
- **An `.rpm` left empty folders behind**: cargo-generate-rpm 0.21.1 can't give a package a folder. The scripts remove them.

## Licences

| New | Licence | In the packages |
|---|---|---|
| cargo-deb, cargo-generate-rpm (tools) | MIT | No |
| `dirs`, now used by the desktop app directly | MIT or Apache-2.0 | It was already, through Tauri |

## Left

- The first tag. M1's artwork is meant to come before the first public package.
- Packages aren't signed, and there is no repository to update from.
- Flatpak doesn't allow a hyphen in the `mr-u0b0dy` part of an app ID: F2 needs `io.github.mr_u0b0dy.audioninja`.
