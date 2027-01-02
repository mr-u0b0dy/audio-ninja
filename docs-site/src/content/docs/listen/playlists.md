---
title: Save and play playlists
---

Save what is in the [queue](queue.md) under a name, and play it again whenever you like, from any device.

:::caution[Status: tested in simulation only]
Tested with short files and an output that makes no sound.
:::

## What you need

- **Audio Ninja** [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about)
- Something in the queue: [music folders](music-library.md), [files you sent](send-files.md) or
  [radio stations](streams-and-queue.md)

## Save one

In the app, open **Sources → Queue**, press **Save** and type a name. On the command line:

```bash
audio-ninja library queue "music/An Album"
audio-ninja playlist save "Road trip"
```

That saves the whole queue, what has played already included. If it is [shuffled](queue.md#shuffle-and-repeat), the
playlist gets the order from before.

If a playlist has that name already, the button says **Replace**, and the queue takes the place of what was in it. On the
command line, add `--replace`.

## Play it

In the app, press **Play** next to it in **Sources → Playlists**. Or open it, and press a track to begin there.

```bash
audio-ninja playlist list
audio-ninja playlist play "Road trip"
```

:::caution[It plays in place of the queue]
What was in the queue before is gone, unless you saved it. To keep the queue, open the playlist and press **+**, or use
`audio-ninja playlist queue "Road trip"`: that adds it at the end.
:::

With shuffle on, it is mixed, and begins with any track. With repeat on, it starts over after its last one.

## Change it

- **Add tracks**: open a folder in **Sources → Music library**, or [search](search.md), and choose the playlist in
  **+ adds to**. Each **+** there now puts a track, or the whole folder, artist or album, at the end of it.
- **Move or remove tracks**: open the playlist. Drag a track by its handle, or press the up and down arrow keys on the
  handle. The cross takes it out.
- **Rename or delete it**: open it, and press the button under the tracks. Deleting keeps the music.
- **Start with an empty one**: type a name under **New playlist** and press **Create**.

On the command line:

```bash
audio-ninja playlist show "Road trip"
audio-ninja playlist add "Road trip" "music/An Album/01 Song.flac"
audio-ninja playlist add "Road trip" https://radio.example/stream.mp3
audio-ninja playlist remove "Road trip" 4
audio-ninja playlist rename "Road trip" "Long road"
audio-ninja playlist delete "Long road"
```

## Good to know

- **A playlist points at your music**, and doesn't copy it. If a file is moved, renamed or deleted, it is skipped.
- **It doesn't change with the queue.** What you add to the queue later isn't in it until you save again.
- **Files you sent stay** as long as they are in a playlist. Otherwise they are
  [deleted after a while](send-files.md#where-uploads-go-and-for-how-long).
- **A radio station never ends**, so a playlist stays on it until you press next.
- **They are on the daemon's computer**, in a folder called `playlists` next to the
  [setup file](../reference/configuration.md#the-setup-file), with a file for each. Copy it when you move to another
  computer.
- Playlist files of other players, such as `.m3u`, can't be opened or written.
- There can be 200 playlists, with up to 10,000 tracks each.

## If something is wrong

- **"the queue is empty"** when you save → fill it first, or make an empty playlist → `--empty` on the command line.
- **A track is skipped** → its file is gone, or its folder is no longer in the music library → the daemon's log says
  which → remove the track, or put the file back.
- **Nothing plays, and the old queue is still there** → not one of its tracks could be loaded → check that the drive with
  your music is connected.
- **An uploaded file can't be deleted** → it is in a playlist, which the message names → take it out there first.

The API is in the [reference](../api/reference.md#playlists).
