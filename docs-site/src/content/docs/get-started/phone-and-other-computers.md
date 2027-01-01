---
title: Control it from your phone or another computer
---

At first, only the computer that runs the daemon can control it. After these steps, any phone, tablet or computer in
your home can that has the code.

:::caution[Status: tested in simulation only]
Tested with a second browser the size of a phone, and with [the Android app](../android/index.md) on emulated phones.
Nobody has reported trying a real phone yet.
:::

## What you need

- The daemon [set up](quick-start.md)
- The other device on the same network
- A network you trust: the code and everything else travel unencrypted

## Let other devices in

1. Start the daemon with the option `--bind 0.0.0.0`:

   - **If you used an installer or a package**, it runs in the background. Write this line in its file `daemon.env`, and
     restart it. [Where that file is, and how to restart](background-service.md#give-it-options) depends on your system:

     ```bash
     DAEMON_OPTIONS='--bind 0.0.0.0'
     ```

   - **If you start it in a terminal**, stop it there with Ctrl+C, and start it like this:

     ```bash
     audio-ninja-daemon --bind 0.0.0.0
     ```

   The [image for Raspberry Pi](../speakers/raspberry-pi.md) lets other devices in from the start.

2. Open the app on that computer, go to **Settings → Phones and other computers** and press **Show the code**. It
   shows a QR code for the Android app, the computer's address, such as `http://192.168.1.20:8080`, and the code to type.

Show the code only to people who may control your speakers: the QR code has it inside.

On a computer without a screen, `audio-ninja token show` prints the code. `hostname -I` prints the address on Linux,
`ipconfig getifaddr en0` on a Mac with Wi-Fi, and `ipconfig` on Windows.

To leave it on without the option, put `bind = "0.0.0.0"` under `[api]` in
[the setup file](../reference/configuration.md#remote-access-and-the-api-token).

## Connect a phone, a tablet or a browser

1. Open the address with `:8080` after it in the browser, such as `http://192.168.1.20:8080`.
2. Type the code and press **Connect**.

The device remembers the code.

## Connect the Android app

[Install it](../android/index.md), press **Scan the code** when it opens, and hold the phone in front of the QR code.

## Connect the desktop app

1. Open **Settings** and press **Add a daemon**.
2. Type the computer's address, without `:8080`, and the code. Press **Connect**.

The app tries both before it switches, so a mistake doesn't disconnect you. **Settings → Daemons** lists the computers
it knows: **Use** switches, and **Forget** removes one with its code.

This doesn't work in a browser. A page there controls only the daemon it came from: for another one, open that one's
address.

## Check it worked

Change the volume on one device. The slider on the other one follows.

## Sign every device out

Open **Settings → Phones and other computers** and press **New code**, or run `audio-ninja token rotate` on the daemon's
computer. The old code stops working at once, and each device asks for the new one.

## If something is wrong

- **The page doesn't open on the phone** → the daemon still listens only to its own computer, or a firewall is in the
  way → [let other devices in](#let-other-devices-in), and allow TCP port 8080.
- **"… didn't accept that code"** → the code was mistyped, or is an old one → copy the one that
  **Settings → Phones and other computers** shows now.
- **The app opens but can't connect, at a name such as `music.example.com`** → the daemon accepts its own page only at
  addresses that look like a home network's → use the number, or see
  [remote access](../reference/configuration.md#remote-access-and-the-api-token).
