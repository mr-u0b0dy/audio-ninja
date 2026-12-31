# Report: K2 discovery, pairing, token storage

- **Plan**: [K2-qr-pairing.plan.md](../plans/completed/K2-qr-pairing.plan.md)
- **Branch**: `feat/K2-qr-pairing`
- **Status**: built and tested in CI on emulated phones. Nobody has tried a real phone, and nothing is published

## What was built

- **The daemon** has `GET /api/v1/auth/pairing`, with the addresses and the token, and announces `_audio-ninja._tcp` over
  mDNS with the computer's name, the port and the version. Both say something only when other devices may connect.
- **Settings, Phones and other computers** shows the QR code after a press on "Show the code", with the addresses and the
  code to type under it. On a daemon that listens only to its own computer it says how to change that, and shows no code.
- **The Android app** scans it, tries all addresses in it at once, lists the daemons it finds, and says when there is no
  Wi-Fi, no permission, or a code that has changed. It targets API 37 and asks for `ACCESS_LOCAL_NETWORK`.
- **The daemons and their codes** are encrypted with AES-256-GCM and a key in the Android Keystore. What the K1 test
  builds kept in the WebView moves there at the first start.

## Decisions

- **Which addresses**: IPv4 addresses in private ranges, at most three, the one on the way to the internet first. Names of
  interfaces that containers, virtual machines and VPNs use are left out, unless nothing else is there.
- **The token goes to every address in the code**, because the phone can't know which one is right. All of them belong to
  the same computer.
- **`GET /auth/pairing` hands out the token.** Who may call it has the token already, or is a program on the daemon's
  computer, which could make a new one. The answer is never cached. Web pages are refused, as everywhere.
- **The code is `audio-ninja://pair?at=…&code=…`** and not a web address: a phone's camera app would open that in the
  browser, which keeps it in its history.
- **The camera is the WebView's** (`getUserMedia`), and the `qr` package reads the picture. Android's own scanners need
  Google Play Services. The page asks for the camera when someone presses "Scan the code", and stops it afterwards.
- **`NsdManager` with a permission, not Android 17's picker for devices**: people can also type an address, which the
  picker doesn't cover.
- **The page asks Android for the list each second** instead of being called: no message from Android into the page, and
  the search ends by itself five seconds after the last question.

## What was tested

On the `.apk` that people get, on emulated phones with Android 16 and 17, against a real daemon at the computer's network
address:

- **Android 17's question** about devices nearby: refused, with what the app says then, and allowed.
- **Finding**: Android's own `NsdManager` hears an announcement on the phone's Wi-Fi, and the app lists the computer. The
  packet is made by the test, because an emulator's Wi-Fi passes no mDNS on. What the daemon really sends was looked at
  separately, its goodbye too.
- **Scanning**: a QR code hangs in front of the emulator's camera, and the app connects with it. Android's back button
  closes the camera.
- **Keeping**: after connecting, and after a second start that remembers the daemon, no file of the app has the code in
  it.
- **Updating**: it installs over the test build of K1 (Android 16). That the daemons move along is tested in the UI only.

In Chromium, a camera that films the QR code from Settings connects too (App End to End).

Not tested: a real phone, a real camera, real Wi-Fi, a router that keeps devices apart, the Keystore of a real phone.

## Licences

| New | Licence | In the app |
|---|---|---|
| `qr` (npm) | MIT or Apache-2.0 | Yes, everywhere: it writes and reads the QR code. No dependencies |
| `mdns-sd`, `if-addrs` in the daemon | MIT or Apache-2.0; MIT or BSD-3-Clause | They were in it before, through the core library |

No new Java or Kotlin library.
