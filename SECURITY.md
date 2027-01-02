# Security Policy

## Supported Versions

| Version | Supported          |
| ------- | ------------------ |
| 0.2.x   | :white_check_mark: |
| < 0.2   | :x:                |

## Reporting a Vulnerability

We take the security of Audio Ninja seriously. If you believe you have found a security vulnerability, please report it to us responsibly.

### How to Report

**Please don't file a public issue.** Use GitHub's private form instead:
[Report a vulnerability](https://github.com/mr-u0b0dy/audio-ninja/security/advisories/new). You need a GitHub account,
and only the maintainer sees what you write.

Please say what the problem is, how to make it happen, and what it could be used for. If you know a fix, add it.

### What to Expect

One person looks after this project in their own time, and answers as soon as they can. The problem is made public
together with you, once a fix is out.

### The daemon's control API

- The daemon's HTTP API listens on `127.0.0.1` by default, so only the same computer can
  reach it.
- Remote access is opt-in (`--bind 0.0.0.0`, or `bind` under `[api]` in the setup file).
  Requests from other devices then need `Authorization: Bearer <token>`; anything else
  gets `401`. The token is random (64 hex characters), made on first use and stored in
  `api-token` next to the setup file with owner-only permissions on Unix. Rotate it with
  `audio-ninja token rotate`.
- `GET /api/v1/auth/pairing` answers with the token, for the QR code in the app's settings. Only
  who may call the API gets it: other devices with the token, and programs on the daemon's
  computer, which can make a new token anyway. The QR code is as secret as the token.
- With remote access on, the daemon announces its computer's name, address and version on the
  network (mDNS). The token isn't in it. `--no-mdns` turns that off.
- The Android app keeps the tokens encrypted, with a key in Android's Keystore.
- Requests from the daemon's own computer don't need the token unless the daemon runs
  with `--require-token-for-loopback`. Use that behind a reverse proxy on the same
  machine, which makes every request look local.
- The daemon serves the app at `/`. Those files are public and hold no token; the API behind
  them needs it as described above.
- Web pages other than the app are refused (`403`) whatever token they send. The app's own page
  is recognised by its address, which has to be an IP address or a local name, so a public site
  can't pass for it by pointing its DNS name at the daemon. `--allow-origin` adds trusted origins.
- The API is plain HTTP: the token is not encrypted on the wire. Enable remote access
  only on trusted networks. TLS is not supported yet.

### Music library and uploads

- Browsing the library and uploading need the API token from other devices, like the rest of
  the API. Whoever has the token can also add any folder of the daemon's computer to the
  library, and see the names and tags of the audio files in it.
- Library paths cannot leave the chosen folders: `..`, full paths and hidden names are
  refused, and symbolic links that lead out are not followed. The folders are only read.
- The tags it has read, with the names and places of the files, are kept in `library-index.jsonl` next to the uploads
  folder. On Linux and macOS only the daemon's user can read that file.
- Uploads are written only to a folder that the daemon made. They are limited in size and
  number, need a known audio extension, and are deleted unless they open as audio. Nothing is
  unpacked. They are deleted again after 30 days or when the folder is full.
- The daemon decodes what it is sent. Send it only files you trust, as with any player.

### Speakers on the network

- Accepting them is off until the daemon is started with `--speaker-port`, `--snapcast-port`, `--sendspin-port` or
  `--aes67-dest`. The first three then listen on every network interface, unless `--speaker-bind`, `--snapcast-bind` or
  `--sendspin-bind` says otherwise.
- Audio Ninja speakers, Android phones and ESP32 boards among them, Snapcast and AES67 have no password and no
  encryption: whoever is on the network can connect and listen. Sendspin is encrypted, and pairing makes sure who is
  on the other side.
- None of these ports takes commands of the control API. The one that describes the AES67 stream (RTSP, TCP 8554) only
  reads.
- The sound for DLNA, Google Cast and HTTP streams is fetched from the API's port with a link that has a token of its own.
- An ESP32 board keeps your Wi-Fi password in its memory as it is, so whoever has the board can read it. Its setup page
  is only on a Wi-Fi of its own, with a password that each board makes up.
- An Auracast broadcast without a code can be heard by anyone near. The code is kept in `auracast-code` next to the setup
  file.

### Microphones

- Calibration, room noise and live inputs open a microphone only while they run. Room noise does that while something
  plays. Cancelling a hum, which the downloads don't have, keeps one open whenever nothing plays, from when you turn it on
  until you turn it off or the daemon ends. Neither records anything, and recordings of a calibration are thrown away after
  it. An Android phone sends its microphone to the daemon only during a measurement that it was asked for, with
  the app open, over the same unencrypted connection as the rest.

### Receivers

- Receivers let phones, apps and music servers play to Audio Ninja (DLNA/UPnP, AirPlay 1,
  Sendspin and Snapcast). They are off until turned on, and listen on ports of their own that
  never serve the control API. Snapcast does not listen: it connects to its server.
- UPnP has no authentication: while the DLNA receiver is on, any device on the local network
  can play a URL on it, control what it plays and set the volume. Turn it on only on
  networks you trust.
- The AirPlay receiver has no authentication and its audio is not encrypted: while it is on,
  any device on the local network can play to it and set the volume. It fetches nothing,
  answers local-network addresses only, takes packets only from the address that opened the
  session, and understands only RTSP, which web pages cannot send. It holds no key of Apple's.
- The Sendspin receiver encrypts what it is sent. Unless it is limited to paired servers
  (**Only paired servers can play** in the app's Settings, or `audio-ninja receivers only-paired
  on`), any device on the local network can play to it and set the volume while it is on.
  It pairs only while someone has opened pairing (five minutes, 20 wrong codes at most), or with
  its token, which is as good as a password. It answers local-network addresses only and refuses web
  pages. Its key, and its pairings with the token, are kept in `sendspin-player-key` and
  `sendspin-player-pairings` next to the setup file, readable by their owner only on Unix. The
  Sendspin server keeps `sendspin-key` and `sendspin-pairings` the same way.
- The Snapcast receiver plays what its server sends, and lets it set the volume. Snapcast has no
  encryption or authentication. Without a set `server` it connects to the first one announced on
  the local network, which any device there can be; set `server` to choose.
- For DLNA, requests from addresses outside the local network, with an `Origin` header, or to a host
  name instead of an address are refused. URLs from other devices may not lead to loopback
  or link-local addresses, directly, by name or through a redirect. Event callbacks go only
  to the address that subscribed.

See [Play from your phone](docs-site/src/content/docs/listen/receivers.md),
[Play from Music Assistant or Snapcast](docs-site/src/content/docs/listen/music-servers.md) and
[Remote access and the API token](docs-site/src/content/docs/reference/configuration.md#remote-access-and-the-api-token).

### Home Assistant (MQTT)

- Off until a broker is set. The daemon connects out to the broker; it opens no port for it.
- Whoever may publish on the broker can play, pause and stop, set the volume, start a live input and
  turn receivers on, without the API token. Protect the broker with logins.
- Whoever may read from the broker sees the title, artist and cover of what plays, but no file paths.
- MQTT over TLS is not built yet: the login crosses the network readable. Use it on a network you trust.
- The password is kept in `mqtt-password` next to the setup file, readable by its owner only. The API can
  set it but never shows it, and it is not logged, not in the setup file and not in events. It is forgotten
  when the broker or the user name changes, so that someone who can only use the API cannot have it sent
  elsewhere.
- Commands that a broker kept (retained) are ignored, and no command names a file or a URL.

See [Home Assistant](docs-site/src/content/docs/home-assistant.md).

### Security Best Practices

When using Audio Ninja:

- Turn on remote access, network speakers and receivers only on a network you trust, and let their ports in from that
  network only. Never forward them from the internet.
- Keep Audio Ninja up to date. The app says when a newer version is out.
- Calibration plays loud tones. Turn your amplifier down before the first one.

### Disclosure Policy

- Security issues will be disclosed publicly after a fix is available
- Credit will be given to reporters (unless anonymity is requested)
- CVE IDs will be obtained for significant vulnerabilities

## Security Hall of Fame

We appreciate responsible disclosure. Contributors who report valid security issues will be acknowledged here (with permission).

---

Thank you for helping keep Audio Ninja and our users safe!
