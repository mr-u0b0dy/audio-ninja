---
title: Play several things in a row
---

The queue holds files and radio stations. When one ends, the next one plays, without a pause in between. You can shuffle
it, repeat it, and save it as a [playlist](playlists.md).

:::caution[Status: tested in simulation only]
Tested with short files, a test station and an output that makes no sound. What is sent to that output was compared
sample by sample; nobody has listened to it.
:::

## Fill it

In the app, the queue is under **Sources → Queue**, and **Now playing** shows the next three items.

- **Click a track, a station or a file** to play it now. It goes in after what is playing, and the rest of the queue
  still follows.
- **Press +** next to a track or a folder to add it at the end.
- **Drag an item by its handle**, or press the up and down arrow keys on the handle, to move it.
- **Click an item** to go to it.

From the command line you add [music folders and tracks](music-library.md#play-from-it), and
[files you send](send-files.md):

```bash
audio-ninja library queue "music/An Album"
```

Anything else goes through the API: a file by its full path on the daemon's computer, or a web address.

```bash
curl -X POST http://localhost:8080/api/v1/queue -H 'Content-Type: application/json' \
  -d '{"file": "/home/me/Music/one.flac"}'
curl -X POST http://localhost:8080/api/v1/queue -H 'Content-Type: application/json' \
  -d '{"url": "https://radio.example/stream.mp3", "title": "Morning radio"}'
```

## Play it

In the app, press play, or next and previous in **Now playing**. On the command line:

```bash
audio-ninja queue list
audio-ninja queue play
audio-ninja queue next
audio-ninja queue previous
```

`queue play 3` plays the third item of the list. These commands need a version
[newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about).
Older ones have them [in the API](../api/reference.md#play-queue), where the calls that move and remove items are too.

## Shuffle and repeat

These need a version [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about).

In the app, the buttons are in **Now playing**, on both sides of the others, and on top of the queue. A filled button
is on. On the command line:

```bash
audio-ninja queue shuffle on
audio-ninja queue repeat all
```

| What you turn on | What happens |
|---|---|
| Shuffle | Everything after the current item is mixed, and the list shows the new order. What has played stays where it is |
| Repeat the queue | After the last item it starts over with the first. If it is shuffled, each round has an order of its own |
| Repeat this one | The current item plays again and again, until you press next, previous or another item |

- **Turn shuffle off**, and the queue has the order from before. It goes on after the item that plays.
- **What you add while it is shuffled** goes where it always goes. The tracks of a folder are mixed among themselves.
- **Move an item in the mix**, and it plays there. Without shuffle it is back in its old place.
- **Next and previous don't repeat one item.** They go to the one beside it.
- Both stay as they are when you clear the queue, and after a restart.

## From one song into the next

This needs a version [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about). Older ones pause
for about a seventh of a second.

A live album or a mix plays as it was recorded: Audio Ninja opens the next song while the current one still plays, and
goes on with it in the same moment. There is nothing to turn on. To the speakers it is one long piece of music, so it
doesn't matter which ones you have. It also works with shuffle, with repeat, and for songs from a web address.

A short pause is left in these cases:

| Case | Why |
|---|---|
| Raw AAC files (`.aac`) | They carry a few hundredths of a second of silence, and don't say how much. In `.m4a` files that is cut off |
| MP3 files without the encoder's note on that (the *LAME tag*) | The same. Most encoders write it |
| `.m4a` from a web address | The same: the note is only read in files on the daemon's computer |
| A song after one below 44.1 kHz, such as an old speech recording | The outputs run as slowly as that, and the song would lose its high notes. So they start again |
| A song that is shorter than about half a second | The next one isn't open in time |
| A web address that takes long to answer: more than about 20 seconds, or 3 after another web address | It is opened shortly before the song ends |

Songs with different sample rates follow each other without a pause too. The outputs then keep the rate they have, and
the next song is converted to it. Press next, or play the song yourself, and they switch to its own rate.

## Good to know

- **A radio station doesn't end**, so the queue stays on it until you press next. If the connection is lost for good,
  the queue goes on.
- **What you load outside the queue isn't part of it.** After `audio-ninja transport load-file`, nothing follows.
- **Removing what is playing** lets it play to its end. The queue doesn't go on after it.
- **The queue is saved.** It is still there after a restart, but doesn't start by itself.
- **What you change counts until the very end of a song.** Only if you remove the next one in its last tenth of a second
  can you hear the beginning of it.
- It holds up to 10,000 items.

## If something is wrong

- **An item is skipped** → it can't be loaded: the file was moved or deleted, or the address doesn't answer. The daemon's
  log says which → remove it from the queue, or put the file back.
- **"File not found"** when you play an item yourself → the same, or the path isn't a full path on the daemon's computer.
