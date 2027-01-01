---
title: Add Google Cast speakers
---

Audio Ninja can play on Google Cast devices: Nest and Google Home speakers and displays, Chromecast, TVs with Google
Cast, and speaker groups. Each one is a [stereo zone](stereo-zones.md): it plays a stereo mix of the whole room, a few
seconds behind it. That is fine for another room, and not for the same one or for a film.

:::caution[Status: tested in simulation only]
Tested with a simulated device. No real one has been tried, so delays, formats and groups may differ on yours.
:::

## What you need

- The device on the same network as the daemon's computer. It may need the internet, because it loads its player from
  Google. You need no Google account for Audio Ninja
- **A daemon that other devices can reach**, because the device fetches its sound from it:

  ```bash
  audio-ninja-daemon --bind 0.0.0.0
  ```

  If Audio Ninja runs in the background, as after an installer or a package, [write the option in its
  file](../get-started/background-service.md#give-it-options) instead, once. A second daemon can't start beside it.

  Other devices then need [the API token](../reference/configuration.md#remote-access-and-the-api-token) to control
  Audio Ninja. The Cast device doesn't
- A firewall on that computer that lets in TCP port 8080, and UDP port 5353 so that devices are found

## Add it

The daemon notices devices by itself.

In the app, open **Room** and turn the device on under **Stereo zones**. On the command line:

```bash
audio-ninja cast search
audio-ninja cast add Den
```

The first command lists what it finds:

```text
name                     device id                            delay ms format  state
Den                      5f9ec1b3ed5979bb4530745bdbe1f4a0         2800   auto  idle
Downstairs (group)       0c5a7e41-9c4e-4a35-8a4b-51e7f3a5a5f0     2800   auto  idle
```

It starts when music plays. While you pause or stop, it plays silence, so that it is ready to go on. `audio-ninja cast
remove Den`, or its switch in the app, stops it after a few seconds.

Devices that you have used are saved, so they work again after a restart of the daemon.

## Check it worked

```bash
audio-ninja cast list
```

shows `playing`, and what went wrong if it doesn't.

## When somebody else casts to it

A Cast device plays one thing at a time. When somebody casts something else to it, or stops it from the Google Home
app, Audio Ninja leaves it alone, and the list shows `taken_over`. To take it back, turn its zone off and on in the
app, or:

```bash
audio-ninja cast start Den
```

## Speaker groups

Groups and stereo pairs from the Google Home app are listed as devices of their own, marked `(group)`. The speakers of
a group keep in time with each other by themselves. The group as a whole plays behind the room.

The link that a single device gets works only from its own address. The link for a group works from any address,
because Google doesn't say which of its speakers fetches the sound. Whoever has that link can listen.

## Set the volume

```bash
audio-ninja cast volume Den         # show it
audio-ninja cast volume Den 40      # set it, 0 to 100
```

This is the device's own volume, on top of Audio Ninja's. Some devices on a TV or receiver have a fixed one.

## Delay: seconds behind your other speakers

Audio Ninja can't make a Cast device play sooner, and it doesn't make the other speakers wait for one. It assumes that
a device stores 3 seconds of sound, which is a guess, sends 0.2 seconds of that early, and shows the rest as its
delay: 2800 ms.

If yours stores more or less, say so. Then the number you see is right:

```bash
audio-ninja cast delay Den 4500
```

## Choose the format

Devices get WAV. FLAC sounds the same and uses about half as much of the network:

```bash
audio-ninja cast format Den flac     # wav, flac or auto (wav)
```

## If something is wrong

- **The device isn't found** → the network keeps devices apart, such as a guest Wi-Fi, or a firewall blocks UDP port
  5353 → put both on the same network, check the firewall, and search again.
- **"the daemon listens on this computer only"** → the device can't fetch its sound → start the daemon with `--bind
  0.0.0.0`.
- **It is on but silent** → it can't reach the daemon → check the firewall. After 10 seconds without a listener the
  daemon tells it to load the sound again by itself.
- **"more than one Cast device is called …"** → two have the same name → use the device id from the list.
- **You don't want the daemon to search** → start it with `--no-cast-search`. Devices that you have used still work.

## Security

The connection to a device is encrypted, but Cast devices sign their own certificates, so the daemon can't be sure
which device answers. It sends only the link to that device's sound, and the volume.

For programs, see [Google Cast in the API reference](../api/reference.md#google-cast-devices).
