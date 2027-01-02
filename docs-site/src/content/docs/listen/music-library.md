---
title: Play your music folders
---

Browse the music on the computer that runs Audio Ninja from any device, and play a track or a whole folder.

:::caution[Status: tested in simulation only]
Tested with generated files and an output that makes no sound. Nobody has tried it with a real collection or a network
drive.
:::

## What you need

- The daemon [running](../get-started/quick-start.md)
- Music in a folder on the daemon's computer, or on a drive connected to it, in
  [a format that plays](formats.md)

For music on another computer or your phone, [send the files](send-files.md) instead.

## Add a folder

In the app, open **Settings → Music library**, type the folder and press **Add folder**. Or on the command line:

```bash
audio-ninja library add ~/Music
audio-ninja library folders
```

If the daemon runs on another computer, give the full path as it is there. The answer shows the folder's id, here
`music`, which starts the path of everything in it:

```text
Added "Music" (music)
See it with `audio-ninja library list music`
```

Audio Ninja only reads these folders. It never changes, moves or deletes anything in them. It refuses a whole drive,
and a folder that is inside one you have already added, or around it.

## Play from it

In the app, open **Sources → Music library** and open the folder. Click a track to play it now, or **+** to put it at
the end of the queue. **Play all** plays the folder with everything in it. On the command line:

```bash
audio-ninja library list                       # your folders
audio-ninja library list "music/An Album"      # what is in one
audio-ninja library queue "music/An Album"     # add all of it to the queue
audio-ninja library queue "music/An Album/01 Song.flac" --play
```

To find something without opening folders, or to browse by artist and album, see [Search your music](search.md).

A folder's own tracks come first, then those of the folders inside it, in name order: 2 comes before 10. The
[play queue](queue.md) plays them one after another. **+** can also add to a [playlist](playlists.md#change-it).

## What you see

- **Files**: the library shows `.wav`, `.flac`, `.mp3`, `.m4a`, `.mp4`, `.aac`, `.ogg`, `.oga`, `.opus` and `.iamf`
  files, and the folders they are in. It leaves out hidden files and folders, whose names start with a dot, and links
  that lead out of the folder.
- **Titles**: title, artist, album and track number come from the file's tags. Without a title you see the file's name.
  IAMF files have no tags, and those in WAV files aren't read.
- **Covers**: the picture inside a FLAC, MP3, M4A or Ogg file shows while it plays. It has to be a JPEG, PNG or WebP
  of at most 8 MB and 5000 pixels a side. Pictures next to the file, such as `cover.jpg`, aren't used.

New files show as soon as you open their folder. [Search](search.md#new-and-changed-files) finds them within a few
minutes.

## If something is wrong

- **A track says "Can't be opened as audio"** (on the command line, "cannot be played") → the file is damaged, or its
  name promises another format than it holds → try it in another player.
- **A folder says "Not available now"** → its drive isn't connected → connect it, and the folder is back.
- **"more than 1000 tracks" when you queue a folder** → that is the most that can be added at once, and nothing was
  added → queue the folders inside it one by one.

## Remove a folder

Press **Remove** next to it in **Settings → Music library**, or:

```bash
audio-ninja library remove music
```

The files stay where they are.

## In the setup file

You can also list the folders in the [setup file](../reference/configuration.md) while the daemon is stopped. Only
`path` is needed:

```toml
[[library.folders]]
path = "/home/me/Music"
name = "Music"
```

The API is in the [reference](../api/reference.md#music-library).
