---
title: Control it from your phone or another computer
---

At first, only the computer that runs the daemon can control it. After these steps, any phone, tablet or computer in your
home can that has the code.

:::caution[Status: tested in simulation only]
Tested with a second browser the size of a phone, on one computer. Nobody has reported trying a real phone yet.
:::

## What you need

- The daemon [set up](quick-start.md)
- The other device on the same network
- A network you trust: the code and everything else travel unencrypted

## Let other devices in

1. On the daemon's computer, stop the daemon and start it like this:

   ```bash
   audio-ninja-daemon --bind 0.0.0.0
   ```

2. In a second terminal there, show the code:

   ```bash
   audio-ninja token show
   ```

3. Find the computer's address on your network, such as `192.168.1.20`. `hostname -I` prints it on Linux,
   `ipconfig getifaddr en0` on a Mac with Wi-Fi, and `ipconfig` on Windows.

To leave it on, put `bind = "0.0.0.0"` under `[api]` in
[the setup file](../reference/configuration.md#remote-access-and-the-api-token). Then you can start the daemon without
`--bind`.

## Connect a phone, a tablet or a browser

1. Open the address with `:8080` after it in the browser, such as `http://192.168.1.20:8080`.
2. Type the code and press **Connect**.

The device remembers the code.

## Connect the Android app

[Install it](../android/index.md), then type the address and the code when it opens.

## Connect the desktop app

1. Open **Settings** and press **Add a daemon**.
2. Type the computer's address, without `:8080`, and the code. Press **Connect**.

The app tries both before it switches, so a mistake doesn't disconnect you. **Settings → Daemons** lists the computers it
knows: **Use** switches, and **Forget** removes one with its code.

This doesn't work in a browser. A page there controls only the daemon it came from: for another one, open that one's
address.

## Check it worked

Change the volume on one device. The slider on the other one follows.

## Sign every device out

Open **Settings → Phones and other computers** and press **New code**, or run `audio-ninja token rotate` on the daemon's
computer. The old code stops working at once, and each device asks for the new one.

## If something is wrong

- **The page doesn't open on the phone** → the daemon still listens only to its own computer, or a firewall is in the
  way → start it with `--bind 0.0.0.0`, and allow TCP port 8080.
- **"… didn't accept that code"** → the code was mistyped, or is an old one → copy what `audio-ninja token show` prints
  now.
- **The app opens but can't connect, at a name such as `music.example.com`** → the daemon accepts its own page only at
  addresses that look like a home network's → use the number, or see
  [remote access](../reference/configuration.md#remote-access-and-the-api-token).
