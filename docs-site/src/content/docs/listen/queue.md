---
title: Play several things in a row
---

The queue holds files and radio stations. When one ends, the next one plays.

:::caution[Status: tested in simulation only]
Tested with short files, a test station and an output that makes no sound.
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

In the app, press play, or next and previous in **Now playing**. Through the API:

```bash
curl -X POST http://localhost:8080/api/v1/queue/play
curl -X POST http://localhost:8080/api/v1/queue/next
curl -X POST http://localhost:8080/api/v1/queue/previous
```

The [reference](../api/reference.md#play-queue) has the calls that move and remove items.

## Good to know

- **A radio station doesn't end**, so the queue stays on it until you press next. If the connection is lost for good,
  the queue goes on.
- **What you load outside the queue isn't part of it.** After `audio-ninja transport load-file`, nothing follows.
- **Removing what is playing** lets it play to its end. The queue doesn't go on after it.
- **The queue is saved.** It is still there after a restart, but doesn't start by itself.
- **There is no repeat or shuffle.**
- It holds up to 10,000 items.

## If something is wrong

- **An item is skipped** → it can't be loaded: the file was moved or deleted, or the address doesn't answer. The daemon's
  log says which → remove it from the queue, or put the file back.
- **"File not found"** when you play an item yourself → the same, or the path isn't a full path on the daemon's computer.
