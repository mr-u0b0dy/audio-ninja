# Plan: K2 discovery, pairing, token storage

- **Card**: K2 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/K2-qr-pairing`

## Steps

1. The daemon tells the app what another device needs (`GET /auth/pairing`: the addresses and the code) and announces
   itself (`_audio-ninja._tcp`), both only when other devices may connect.
2. Settings shows that as a QR code, after a press, because it is as secret as the code.
3. The Android app scans it in its own page, with the camera of the WebView and a small package that reads QR codes: no
   Google Play Services, and the same code can be tested in a browser.
4. Kotlin does what the page can't: `NsdManager` finds daemons, the Keystore encrypts their codes, and Android is asked
   for the home network. Then `targetSdk` can be 37.
5. Messages that say what is wrong: no Wi-Fi, no permission, a code that has changed.
6. Tests on an emulator: a QR code in front of the virtual camera, an announcement on its Wi-Fi, and a search for the
   code in the app's files.

## Not in K2

Media controls (K3), a name for each daemon, turning remote access on from the app.
