---
title: Add AES67 receivers
---

AES67 is how professional audio equipment sends sound over a network. Audio Ninja can send one AES67 stream that
carries up to eight speakers of your layout, for Dante devices in AES67 mode, RAVENNA and Livewire equipment, and
receivers in software.

:::caution[Status: tested in simulation only]
Written from the public standards that AES67 builds on, and tested with receivers written for the tests. No real AES67
equipment has been tried. Please [report what works and what
doesn't](https://github.com/mr-u0b0dy/audio-ninja/issues).
:::

## What you need

- An AES67 receiver on a wired network that lets multicast through
- An address for the stream that no other one uses, such as `239.69.1.10:5004`
- No other PTP program on the daemon's computer, such as `ptp4l`

## Allow the clock ports

AES67 devices share a clock through PTP, which uses UDP ports 319 and 320. Linux keeps those for programs with special
rights. Give the daemon only that one:

```bash
sudo setcap cap_net_bind_service=+ep "$(command -v audio-ninja-daemon)"
```

Do this again each time you build, install or update the daemon, before you start it again. Without this right, a daemon
with AES67 doesn't start at all. Starting it with `sudo` works too, but then it runs as another user, with a setup file
of its own and often without your sound outputs.

**Only with a Linux package of 0.2.0-rc.1**, this isn't enough, because its service takes no rights from a program's file.
Allow it for your own service with `systemctl --user edit audio-ninja-daemon`, and these two lines:

```ini
[Service]
NoNewPrivileges=no
```

## Start the daemon

```bash
audio-ninja-daemon --aes67-dest 239.69.1.10:5004 --aes67-channels 8
```

- `--aes67-channels` is the number of channels, 1 to 8. Without it, the stream has 2.
- `--aes67-name` is what receivers show, "Audio Ninja" unless you change it.
- `--aes67-source` is this computer's address on the audio network. Give it if the computer is on several networks.
- `--aes67-rtsp-port` is the TCP port where RAVENNA equipment reads what the stream holds, 8554 unless you change it. It
  needs a version [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about), as does everything about
  RAVENNA on this page.

If Audio Ninja runs in the background, as after an installer or a package,
[write the options in its file](../get-started/background-service.md#give-it-options) instead, once. A second daemon
can't start beside it. In a terminal, give them each time.

## Set up the receiver

1. Find the stream in the receiver's list, by its name. Audio Ninja announces it in both usual ways:

   - **SAP**, for Dante Controller with devices that have AES67 turned on. The stream shows within half a minute.
   - **RAVENNA's way** (mDNS and RTSP), for RAVENNA equipment and its tools. The stream shows within seconds.

   Some receivers take an address instead. `audio-ninja aes67` shows it, such as
   `rtsp://192.168.1.20:8554/by-name/Audio%20Ninja`. Others take the description itself (SDP). Print it:

   ```bash
   audio-ninja aes67 --sdp
   ```

2. Set the receiver's latency, or "link offset", to **10 ms**. If it can't do that, start the daemon with
   `--aes67-latency-ms` and the value it has. All receivers of the stream need the same one. If the two differ, these
   speakers are early or late by the difference.

## Assign speakers

In the app, open **Room**, press what a speaker plays on, choose the AES67 stream and a channel, and press **Save
wiring**. Or:

```bash
audio-ninja layout set 5.1
audio-ninja routing set \
  FL=aes67@0 FR=aes67@1 C=aes67@2 LFE=aes67@3 SL=aes67@4 SR=aes67@5
```

You can wire other speakers to other outputs. They stay in time with the stream.

## Check it worked

```bash
audio-ninja aes67
```

```text
Audio Ninja → 239.69.1.10:5004 from 192.168.1.20, 8 channels, 10 ms latency, in use
Description for RAVENNA equipment: rtsp://192.168.1.20:8554/by-name/Audio%20Ninja
PTP domain 0: leading (this daemon is the grandmaster)
```

Pause the music, then `audio-ninja routing tone SL` plays a tone on that channel. A receiver shows no signal while
nothing plays.

## Which clock is used

Without a choice, the daemon follows the best clock on the network, and gives the time itself when there is none. It
announces itself with a low rank (priority 250), so most other devices win.

| Option | What it does |
|---|---|
| `--aes67-ptp auto`, the default | Follows a better clock, or gives the time if there is none |
| `--aes67-ptp lead` | Always gives the time |
| `--aes67-ptp follow` | Only follows. Without another clock, nothing is sent |
| `--aes67-ptp-domain 1` | Uses another PTP domain than 0 |

The daemon measures time in software, so its clock is good to tens of microseconds, not to less than one as in devices
made for it. That is enough for speakers, but not for mixing the stream with other sources sample by sample.

## If something is wrong

- **"PTP uses ports 319 and 320"** when the daemon starts → it may not open them → [allow them](#allow-the-clock-ports).
- **"listening (no time yet, so nothing is sent)"** in `audio-ninja aes67` → there is no clock to follow → wait a few
  seconds, or use `--aes67-ptp auto`.
- **The receiver doesn't list the stream** → multicast is blocked, or the daemon uses the wrong network → give
  `--aes67-source`, or load the SDP by hand.
- **RAVENNA equipment lists the stream but can't open it** → a firewall on the daemon's computer blocks TCP port 8554 →
  allow it.
- **"RAVENNA equipment can't find the AES67 stream"** when the daemon starts → another program has the port → give
  another one with `--aes67-rtsp-port`. Receivers learn it by themselves.

[Network protocols](protocols.md#aes67) has the details of what is supported.
