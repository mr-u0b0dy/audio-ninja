---
title: Play from Music Assistant or Snapcast
---

Make Audio Ninja one of the players of a music server in your home, and hear its music on your whole layout.

| Your server | Turn on | Who connects |
|---|---|---|
| [Music Assistant](https://www.music-assistant.io), or another Sendspin server | Sendspin | The server finds Audio Ninja and connects to it |
| Snapcast (`snapserver`), also one that Music Assistant plays to | Snapcast | Audio Ninja connects to the server |

:::caution[Status: tested in simulation only]
Sendspin was tested with aiosendspin 14.0.2, the library that Music Assistant uses, and with a test server. **Nobody
has tried the Music Assistant app itself.** Snapcast was tested with the server's own version 0.27.0, on one computer.
Nobody has heard either next to other speakers in the house.
:::

To send sound the other way, from Audio Ninja *to* speakers, see [Snapcast speakers](../speakers/snapcast.md) and
[Sendspin players](../speakers/sendspin.md).

## What you need

- The daemon [running](../get-started/quick-start.md), on the same local network as the server
- If its computer has a firewall, these ports open to your local network:

| | TCP | UDP |
|---|---|---|
| Sendspin | 8928 | 5353 |
| Snapcast | None. It connects to port 1704 of the server | 5353, to find the server |

## Music Assistant (Sendspin)

In the app, open **Sources → Phones and apps** and turn on **Sendspin (Music Assistant)**. Or on the command line:

```bash
audio-ninja receivers enable sendspin --name "Living room"
```

The server should then list "Living room" as a player. In the app you set the name under **Settings → Play from a phone
→ Name and port**.

Until you [say otherwise](#pair-and-keep-others-out), **any device on your local network can play to it** and change the
volume while it is on. The connection is encrypted.

### Pair, and keep others out

Pairing makes sure that the server is yours, and lets you keep every other one out.

1. In the app, open **Settings → Play from a phone** and press **Pair a server** under Sendspin.
2. Within five minutes, pair the player in the server. The app then shows six digits.
3. Type them into the server.
4. Turn on **Only paired servers can play**.

Or on the command line:

```bash
audio-ninja receivers pair              # shows the code and waits
audio-ninja receivers only-paired on
```

- **After a wrong code** there is a new one.
- **To pair a second server, stop the music first.** While one plays, others can't pair.
- **Some servers take a token** in place of the code. It works at any time, for anyone who has it, so keep it like a
  password. The app shows it under **Pair with a token instead**, and `audio-ninja receivers pair --show-token` prints
  it.
- **To undo a pairing**, press **Forget** next to the server, or run `audio-ninja receivers forget "Music Assistant"`.
- Audio Ninja remembers the last 32 servers.

## Snapcast

In the app, open **Sources → Phones and apps** and turn on **Snapcast**. Or on the command line:

```bash
audio-ninja receivers enable snapcast --name "Living room"
```

It connects to the first Snapcast server it finds on your network. To choose one, use the command line:

```bash
audio-ninja receivers enable snapcast --server 192.168.1.5        # port 1704
audio-ninja receivers enable snapcast --server music.local:1705
audio-ninja receivers enable snapcast --server ""                 # look for one again
```

- It plays PCM, FLAC and Opus streams, but not Ogg. In the server's settings, `codec` has to be `flac` (the usual one),
  `opus` or `pcm`.
- Snapcast has no passwords or encryption. Without `--server`, any device on your network that says it is a Snapcast
  server can be the one it plays from.
- Snapcast servers send no titles or covers.

## Check it worked

```bash
audio-ninja receivers list
```

```text
receiver   name                       port  state
…
snapcast   Living room                1704  playing, connected to 192.168.1.5:1704
sendspin   Living room                8928  on, nobody is sending
```

## Good to know

- **Volume**: the server's slider moves Audio Ninja's own volume, for everything it plays, and the other way round. It
  is saved.
- **When something is already playing**, the last to start takes over, unless you
  [choose otherwise](receivers.md#when-something-is-already-playing). Anything you play in Audio Ninja itself takes over
  from the server. To go back, stop the music on the server and start it again.
- **Pausing in Audio Ninja doesn't pause the server.** What it sends meanwhile is skipped.
- **When two Sendspin servers want to play**, the one that plays goes first, and after that the one that played last.
- **In step with other players**: the server says when each sound is to be heard, and Audio Ninja keeps to that for a
  sound card on its own computer. Network speakers and stereo zones add a delay of their own, and play that much later.
  None of this has been measured.
- Sendspin sound is stereo at 48 kHz.

## If something is wrong

- **"looking for a Snapcast server on the network"** doesn't go away → the server doesn't announce itself, or it is on
  another network → give its address with `--server`.
- **"not connected: …"** → the server is off, or a firewall is in the way. Audio Ninja goes on trying, at first after a
  second and then up to every 30 seconds.
- **"mDNS is turned off (--no-mdns)"** → a Sendspin server can't find the player, and Snapcast needs `--server` → start
  the daemon without that option, or give the address.
- **Music Assistant doesn't list the player** → it is on another network or in a container that doesn't see
  announcements (mDNS) → put both on the same network.

## In the setup file

```toml
[receivers.sendspin]
enabled = true
name = "Living room"        # default: Audio Ninja
port = 8928
unpaired_access = false     # only paired servers; left out: any may play

[receivers.snapcast]
enabled = true
name = "Living room"
server = "192.168.1.5"      # left out: look for one on the network
```

Two files next to the setup file belong to Sendspin: `sendspin-player-key`, by which servers know this player, and
`sendspin-player-pairings`. Take both with you when you move the setup to another computer, and give them to nobody.

The API is in the [reference](../api/reference.md#receivers).

Sendspin is a trademark of the Open Home Foundation. Audio Ninja is not affiliated with it, or with Music Assistant or
Snapcast.
