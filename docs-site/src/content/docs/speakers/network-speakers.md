---
title: Add network speakers
---

`audio-ninja-speaker` turns any computer with an audio output into a speaker: a Raspberry Pi with a DAC, an old laptop,
a mini PC behind an amplifier. Each one plays one speaker of your layout, in time with the others. It can also play
[the whole room on headphones, or a stereo mix](#headphones-and-stereo-mixes). An Android phone can do
all this with [the app](phone-as-speaker.md), and a small ESP32 board with [firmware of its own](esp32.md) all but the
headphones.

:::caution[Status: tested in simulation only]
Tested with the program itself, on one computer. It has not been tried on real speakers, on a Raspberry Pi or over
Wi-Fi.
:::

If you already have Snapcast clients, you can [use those](snapcast.md) instead.

## What you need

- The daemon on one computer, and another computer with an audio output for each speaker
- Both on the same network. A firewall on the daemon's computer must let in UDP ports 4850 and 4851, and 5353 so that
  speakers find it by themselves
- A network you trust. Anyone on it can connect a speaker and listen: there is no password and no encryption

## Put the program on the speaker's computer

For a Raspberry Pi there is [a ready-made image](raspberry-pi.md): write it to the memory card, and it starts as a
speaker.

On Debian, Ubuntu, Fedora or Arch, download the `audio-ninja-speaker` package from the
[releases page](https://github.com/mr-u0b0dy/audio-ninja/releases) and install it as in
[Install](../get-started/install.md#download-it). The installers for Windows and macOS bring the program along. For other
systems, it is in the file with all three programs.

Or build it. It doesn't need Node.js or the app, so after the `git clone` in
[Install](../get-started/install.md#build-it) this is enough:

```bash
cargo install --path crates/speaker
```

## Start the daemon

```bash
audio-ninja-daemon --speaker-port 4850 --timesync-port 4851
```

It needs both: speakers say hello on the first port and keep their clocks in step on the second.

If Audio Ninja runs in the background, as after an installer or a package,
[write the options in its file](../get-started/background-service.md#give-it-options) instead, once. A second daemon
can't start beside it. In a terminal, give them each time. The [Raspberry Pi image](raspberry-pi.md) of the daemon has
them already.

## Start each speaker

```bash
audio-ninja-speaker --id living-left --name "Living room left"
```

It looks for the daemon, and says when it has found it:

```text
found Audio Ninja on den at 192.168.1.20:4850
speaker living-left started; the daemon lists it as rtp:living-left
```

- `--id` is what your wiring refers to, so keep it the same. Without it, the speaker uses the computer's name.
  Letters, digits, `-`, `_` and `.` are allowed.
- `--server 192.168.1.20` goes to that daemon without searching.
- `--output` chooses the output to play on. `audio-ninja-speaker --list-outputs` lists them. Without it, the speaker
  uses the system's default output. On a stereo output, both sides play the same channel.

### Start it with the computer

The `audio-ninja-speaker` [package for Linux](../get-started/install.md#make-packages-for-linux) has a service that starts
with the computer, without anybody logged in, and looks for the daemon until it finds it. Write the options in
`/etc/default/audio-ninja-speaker`:

```bash
SPEAKER_OPTIONS='--status-every 0 --id living-left --name "Living room left"'
```

Then start it again, and see what it says:

```bash
sudo systemctl restart audio-ninja-speaker
journalctl -u audio-ninja-speaker -f
```

The service plays straight to a sound card, not through the sound of somebody's session. If it says that it can't open
the default output, choose a card with `--output`. `sudo audio-ninja-speaker --list-outputs` lists them.

## Assign speakers

In the app, open **Room**, press what a speaker of your layout plays on, choose the network speaker and press **Save
wiring**.

On the command line, a network speaker is always on channel 0:

```bash
audio-ninja layout set 5.1
audio-ninja routing set \
  FL=cpal:default@0 FR=cpal:default@1 C=cpal:default@2 LFE=cpal:default@3 \
  SL=rtp:living-left@0 SR=rtp:living-right@0
```

Take the names of the computer's own outputs from `audio-ninja sinks list`: `cpal:default` is one on Linux.

The wiring is saved. A speaker that you switch off keeps its place, and plays again when it comes back.

## Check it worked

```bash
audio-ninja sinks list
```

lists `rtp:living-left`. Pause the music, then `audio-ninja routing tone SL` plays a tone on that speaker only.

While music plays, the speaker says every 10 seconds how it is doing:

```text
connected; clock in step (round trip 0.1 ms); playing pcm, timing +0.19 ms; 1449 packets, 0 late, 0 frames lost, …
```

`timing` is how far it is from the moment the sound should be heard, as far as its sound card reports. To check it
with a microphone, [measure it](measure-sync.md).

## Headphones and stereo mixes

A speaker can ask for what it plays. It needs no wiring then:

```bash
audio-ninja-speaker --id my-headphones --mode binaural
```

| `--mode` | You hear |
|---|---|
| `binaural` | The whole layout on headphones, every speaker from its own direction |
| `stereo_zone` | A [stereo mix](stereo-zones.md) of the whole layout, for a pair of speakers |
| `channel:SL` | One speaker of the layout, here `SL` |
| none | The channel you wire to it, as above |

- **Joining and leaving**: it can come and go while the room plays. A live input restarts once, with a short gap, when
  the first speaker joins.
- **Which way you face**: `--facing 90` turns a mix for somebody who looks 90 degrees to the right of the layout's
  front, and `--facing -90` to the left.
- **What it follows**: the volume, loudness, dynamic range and tone settings, but not the trim, delay and correction
  of the room's speakers. Calibration sounds are left out of the mixes.
- **A single channel is a speaker of the room**, so it follows [bass management](../room/bass-management.md):
  `channel:LFE` makes a network subwoofer that also gets the bass of small speakers.
- **If the speaker is also wired**: a mix goes first, and the wired channel comes back when you start the speaker
  without `--mode`. With `channel:`, the wiring goes first.

Nothing about this is saved in the daemon, so start the speaker with the same `--mode` each time. The app shows these
speakers under **Room**, in the lists **Headphones** and **Speakers that choose for themselves**. The headphone mix
is for the same [ears](../sound/headphones.md#use-other-ears) as the rest of Audio Ninja, which you choose in the app
under **Sound**.

## Save bandwidth: Opus

A speaker gets uncompressed sound (PCM) unless you choose Opus for it, in the app with **Sent as** in its wiring, or:

```bash
audio-ninja sinks codec rtp:living-left opus
```

| Codec | For each speaker, at 48 kHz | Sound |
|---|---|---|
| `pcm`, the default | About 820 kbit/s | Lossless |
| `opus` | About 120 kbit/s | Lossy, 96 kbit/s for one channel |

The numbers were measured in a test and include what the network adds. A stereo or headphone mix takes about twice as
much. Use Opus on busy Wi-Fi or for many speakers, and PCM on a cable. You can change it while music plays, after a
short gap, and speakers on Opus stay in time with those on PCM.

## Timing and sync

Every packet of sound says when it must be heard, and each speaker follows the daemon's clock. [How speakers stay in
time](sync.md) explains it.

## If something is wrong

- **"no daemon found yet"** → the daemon runs without the two ports, or something between the two computers blocks the
  search → start the daemon as above, then try `--server` with its address.
- **The speaker isn't in `sinks list`** → it hasn't been heard from for 5 seconds → check that it runs and that the
  firewall lets it through.
- **"clock not in step yet"** doesn't go away → the time port is blocked → let in UDP port 4851.
- **`packets … late` grows** → the network is too slow or busy → choose Opus, or use a cable.
- **You want a stereo pair from one computer** → a speaker plays one wired channel → start the program twice, with a
  different `--id` and `--output`.

## Protocol

A speaker tells the daemon how slow its output is, and gets its sound that much earlier. Bluetooth headphones on such a
computer play in time too, unless they need more than 0.35 seconds.

To write a speaker of your own, see [Network protocols](protocols.md#the-audio-ninja-speaker-protocol).
