---
title: Run it in the background
---

With a Linux package, the daemon is a service: it starts when you log in, plays through the sound of your own session,
and can read the music in your home folder. The installers for [Windows](#on-windows) and [macOS](#on-macos) set up the
same.

:::caution[Status: tested in simulation only]
Installed, used, updated and removed on fresh Debian 12 and 13, Ubuntu 24.04 and 26.04, Fedora 44 and 45, and Arch
Linux, with a virtual sound card. The Windows and macOS installers went through the same,
without sound. Nobody has tried any of them with real speakers yet.
:::

## What you need

- Linux with systemd, and the `audio-ninja` [package](install.md#download-it)
- No other daemon that starts by itself. If you once set one up under `/etc/systemd/system`, see
  [Move from a service you made](#move-from-a-service-you-made)

## Start it

Install the package. The service starts at once for everyone who is logged in, and at each login from then on. On Arch
you turn it on yourself, once:

```bash
systemctl --user enable --now audio-ninja-daemon
```

Open `http://localhost:8080` and go on with the [quick start](quick-start.md#2-open-the-app).

These commands are for your own service, without `sudo`:

```bash
systemctl --user status audio-ninja-daemon     # is it running?
journalctl --user -u audio-ninja-daemon -f     # what it says, as it happens
systemctl --user restart audio-ninja-daemon    # after changing its setup file
systemctl --user stop audio-ninja-daemon       # until the next login
```

## Give it options

Most settings are in the app or in [the setup file](../reference/configuration.md#the-setup-file). Some, such as
[network speakers](../speakers/network-speakers.md), need an option of the daemon. When a page tells you to start
`audio-ninja-daemon` with one, write it in the file `daemon.env` instead, and restart the daemon. All options go on one
line, so add a new one to those that are there. This line lets other devices in, and accepts network speakers:

```bash
DAEMON_OPTIONS='--bind 0.0.0.0 --speaker-port 4850 --timesync-port 4851'
```

| System | The file | How to restart it |
|---|---|---|
| Linux | `~/.config/audio-ninja/daemon.env` | `systemctl --user restart audio-ninja-daemon` |
| Windows | `%APPDATA%\audio-ninja\daemon.env` | Sign out and in |
| macOS | `~/Library/Application Support/audio-ninja/daemon.env` | [With a command](#on-macos) |
| [Raspberry Pi image](../speakers/raspberry-pi.md) | `/home/audio-ninja/.config/audio-ninja/daemon.env`, with SSH and `sudo`. The three options above are there from the start | Restart the Pi |

If the file isn't there, make it. [All options](../reference/configuration.md#daemon-options).

## Let it run without a login

On a computer without a screen, let your services start with the computer:

```bash
sudo loginctl enable-linger "$USER"
```

If that computer has no PipeWire or PulseAudio, you also need the right to use its sound cards. It counts from the next
restart of the computer:

```bash
sudo usermod -aG audio "$USER"
```

## Turn it off

For you alone, until you use `unmask` in place of `mask --now`:

```bash
systemctl --user mask --now audio-ninja-daemon
```

For everyone on this computer, from their next login on:

```bash
sudo systemctl --global disable audio-ninja-daemon
```

An update keeps both.

## Remove it

```bash
sudo apt remove audio-ninja     # Debian and Ubuntu
sudo dnf remove audio-ninja     # Fedora
sudo pacman -R audio-ninja      # Arch
```

This stops the service. It deletes nothing of yours, and `apt purge` doesn't either. If you want that gone too, delete:

- `~/.config/audio-ninja`: your setup, the code for other devices, and `daemon.env`
- `~/.local/share/audio-ninja`: music that was [sent to the daemon](../listen/send-files.md), and what it has read from
  the tags of your music

Music in your own folders is never touched.

## On Windows

The daemon starts when you sign in, without a window. It keeps what you set up in the folder `audio-ninja` under
`%APPDATA%`.

- **Options**: in [`daemon.env`](#give-it-options), in that folder. They count from the next sign-in.
- **What it says**: `daemon.log`, in the folder `audio-ninja` under `%LOCALAPPDATA%`. Each start begins a new one.
- **Turn it off**: in **Settings**, **Apps**, **Startup**. An update keeps that.
- **Stop it now**: `taskkill /F /IM audio-ninja-daemon.exe` in a terminal. To start it again, sign out and in.
- **The firewall**: Windows asks once whether the daemon may use your network. Speakers and players on other devices need
  that, on private networks.
- **Remove it**: in **Settings**, **Apps**, **Installed apps**. What you set up and sent to it stays in the two folders.

## On macOS

The daemon starts when you log in. It keeps what you set up, and music that was sent to it, in
`~/Library/Application Support/audio-ninja`.

- **Options**: in [`daemon.env`](#give-it-options), in that folder. Then restart it.
- **What it says**: `daemon.log`, in that folder. Each start begins a new one.
- **The local network**: macOS asks once whether Audio Ninja may find devices there. Speakers and players on other devices
  need that. You can change it in **System Settings**, **Privacy & Security**, **Local Network**.
- **Turn it off**: in **System Settings**, **General**, **Login Items & Extensions**. An update keeps that.

```bash
# Restart it
launchctl kickstart -k "gui/$(id -u)/io.github.mr-u0b0dy.audioninja.daemon"
# Remove the app, the daemon and the commands. Your setup stays
sudo "/Applications/Audio Ninja.app/Contents/Resources/uninstall"
```

## Move from a service you made

Earlier versions of these pages had a service for the whole system. It keeps its setup in `/var/lib/audio-ninja` and
can't see `/home`. The two can't run at once, because both use port 8080. To move to the package's service:

```bash
sudo systemctl disable --now audio-ninja-daemon
sudo rm /etc/systemd/system/audio-ninja-daemon.service /usr/local/bin/audio-ninja-daemon
mkdir -p ~/.config/audio-ninja
sudo install -m 600 -o "$USER" /var/lib/audio-ninja/daemon.toml ~/.config/audio-ninja/daemon.toml
systemctl --user restart audio-ninja-daemon
```

Look in `/var/lib/audio-ninja/uploads` for music before you delete the old folder. Other devices need the new code.

## If something is wrong

- **`can't listen on http://127.0.0.1:8080` in the journal** → another program has the port, or somebody else who is
  logged in runs the service → stop that one, or set another `port` under `[api]` in the setup file. The service gives up
  after five tries, so restart it then.
- **`audio-ninja-daemon` in a terminal says the same** → the service is running already → use the app, or stop the service
  first.
- **The app only offers "Test output, no sound"** → the service started before a sound card was there → restart it.
