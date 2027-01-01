---
title: Legal
---

Which licence Audio Ninja has, what is inside it, and how it relates to other companies' products.
This page describes the project. It is not legal advice.

## Licence

Audio Ninja is open source under the
[Apache License 2.0](https://github.com/mr-u0b0dy/audio-ninja/blob/main/LICENSE).

The programs also contain other people's software, under the MIT, BSD, ISC, zlib, Unicode and Mozilla
Public 2.0 licences, a font under the SIL Open Font License, and measurements of a dummy head's ears by the
MIT Media Laboratory. The
[NOTICE file](https://github.com/mr-u0b0dy/audio-ninja/blob/main/NOTICE) names the main parts, and
release archives and packages come with every licence text in `THIRD-PARTY-LICENSES.txt`.

No GPL or LGPL code is built into the programs. On Linux the programs use libraries that your system provides, some
of them LGPL, such as ALSA's and, for the desktop app, GTK. They are not part of Audio Ninja.

## The images for Raspberry Pi

The [images for a memory card](speakers/raspberry-pi.md) are Raspberry Pi OS Lite with Audio Ninja added and some
packages removed, so they hold several hundred packages by other people, unchanged and each under its own licence. The
texts are on the card, in `/usr/share/doc`.

- **Source code**: many of these licences, such as the GPL, ask that whoever passes on the program also passes on its
  source code. It is in `audio-ninja-raspberry-pi-sources.tar`, next to the images.
- **Firmware**: the Raspberry Pi's own and that of its Wi-Fi chips have no source code. Their owners allow passing them
  on unchanged, for use on that hardware only. So use the images only on a Raspberry Pi.
- **Left out**: Raspberry Pi Connect, which isn't open source.

Raspberry Pi is a trademark of Raspberry Pi Ltd.

## The firmware for ESP32 boards

The [files for ESP32 boards](speakers/esp32.md) also contain Espressif's
[ESP-IDF](https://github.com/espressif/esp-idf) with FreeRTOS, lwIP, Mbed TLS, Newlib and wpa_supplicant, under the
Apache, MIT and BSD licences. Espressif gives its Wi-Fi code without source, under the Apache License. The texts are in
`audio-ninja-speaker-esp32s3-licences.txt` and `audio-ninja-speaker-esp32-licences.txt`, next to the files.

ESP32 is a trademark of Espressif Systems. The firmware isn't made or endorsed by Espressif.

## Audio formats

[Audio formats](listen/formats.md) lists what plays. All of it is decoded by open-source software.

Formats that need a proprietary decoder or a licence from their owner are not supported and not
planned. That includes Dolby Digital, Dolby TrueHD, Dolby Atmos and DTS. A layout name such as 7.1.4
only counts speakers. It doesn't mean that such a format plays.

A software licence doesn't cover patents that others may hold on a format. Opus and the IAMF decoder come
with patent licences, which are in the list above. For any other format, AAC included, find out what
applies to you before you distribute or sell something with Audio Ninja in it.

## Other companies' products

Audio Ninja is an independent project. It is not made, endorsed or certified by any of the companies
whose products it works with.

- **Google Cast**: Audio Ninja asks a device to open Google's Default Media Receiver, the player that
  Google offers to any app, and gives it the address of a stream. It is written from Google's public
  documentation and the published message format.
- **AirPlay 1**: the receiver is written from public, unofficial descriptions of the protocol and
  internet standards. It contains no code or keys from Apple, so it only takes unencrypted audio.
- **DLNA and Sonos**: these use the public UPnP specifications.
- **Snapcast, Sendspin and AES67**: these are written from the protocol descriptions and internet
  standards, without code from other programs.
- **Spotify**: Audio Ninja has no Spotify code and doesn't come with Spotify's player. The
  [guide](listen/spotify-connect.md) uses Spotify Soloist, which you get from Spotify, with your own key
  and under [Spotify's terms](https://developer.spotify.com/terms) and
  [policy](https://developer.spotify.com/policy). Among other things, they forbid altering Spotify's
  content and mixing it with other sound. We found nothing in them about correcting sound for a room, so
  read them and decide for yourself.

## Names

Product names and trademarks belong to their owners. They are used here only to say what Audio Ninja
does or doesn't work with.

If something of yours is used here in a way it shouldn't be, please
[open an issue](https://github.com/mr-u0b0dy/audio-ninja/issues).
