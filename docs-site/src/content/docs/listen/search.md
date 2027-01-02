---
title: Search your music
---

Find a song, an artist or an album in your [music folders](music-library.md), or browse by artist and album, from any
device.

:::caution[Status: tested with generated files only]
Tested with 50,000 short files that a program made, on a fast disk: reading them took about a minute, and a search about
10 milliseconds. Nobody has tried it with a real collection, a network drive or a Raspberry Pi.
:::

## What you need

- **Audio Ninja** [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about)
- A [music folder](music-library.md#add-a-folder) in the library

## Search

In the app, open **Sources** and type under **Search your music**. Words can be in any order and can be cut short: `low
wat` finds "Low Water" by The Lowlands. Capitals, accents and punctuation make no difference, so `bjork` finds "Björk".

You see artists, albums and tracks, the best match first. Press a track to play it now, or **+** to add it to the end of
the queue, or of the [playlist](playlists.md#change-it) you choose in **+ adds to**. Press an artist or album to open it.

## Browse by artist or album

Choose **Artists** or **Albums** under the search field. An artist's page has their albums, then their songs on other
albums. An open artist or album has **Play all**, and **+** for everything in it, as a folder does.

## On the command line

```bash
audio-ninja library search low wat
audio-ninja library artists
audio-ninja library albums
```

Each artist and album has a path, which works wherever a folder's does:

```text
album:16fab0257d417a0b
    Tidal Lines | The Lowlands | 2 tracks | 7:31
```

```bash
audio-ninja library list album:16fab0257d417a0b            # its tracks
audio-ninja library queue album:16fab0257d417a0b --play
audio-ninja playlist add "Road trip" album:16fab0257d417a0b
```

## What counts as an artist and an album

It all comes from the tags in your files.

- **An artist** is who a song or its album is by. A name with guests, such as "Anna feat. Ben", isn't in the list of
  artists if the album is Anna's. A search finds it.
- **An album** is the songs with the same album and album artist. If your files name no album artist, it is the songs of
  that album in one folder, with folders such as `CD 1` and `CD 2` taken together.
- **The same album twice**, such as in FLAC and in MP3, shows as two albums.
- **Files without tags** are in no album and by no artist. A search still finds them by the names of the file and its
  folders. WAV and IAMF files always count as such, because Audio Ninja reads no tags from them.

## New and changed files

The daemon reads the tags of all your music in the background, once. After that it only looks for what is new, changed or
gone: when it starts, and when you search or browse by artist or album and it last looked more than 5 minutes ago. On a
drive where looking takes long, it waits longer. To have it look now:

```bash
audio-ninja library rescan
```

While it reads, the app says "Still looking through your music", and you can already find what it has read.

A drive that isn't connected isn't searched. Its music is back as soon as the drive is, without being read again.

## Good to know

- Up to 200,000 files are searched.
- An artist or album with more than 1000 tracks can't be added at once. Add an artist's albums one by one.
- Genres, years and composers aren't searched, and mistyped words find nothing.

## If something is wrong

- **A song isn't found** → its tags say something else, or it was added a moment ago → open its folder in **Folders**:
  that reads the files in it at once.
- **An album is there several times** → its files name different album artists, or none and are in several folders →
  give them the same album artist in a tag editor.
- **No artists or albums at all** → the files have no tags → browse by **Folders**.

The API is in the [reference](../api/reference.md#get-librarysearch).
