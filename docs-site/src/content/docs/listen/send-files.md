---
title: Send files from another device
---

Play a file that is on your phone or another computer. It is copied to the computer that runs Audio Ninja, kept there
for a while, and played like any other.

:::caution[Status: tested in simulation only]
Tested by sending files from the command line and from test programs. Nobody has tried it with a real phone.
:::

## What you need

- The app [open on that device](../get-started/the-app.md#open-it), which needs
  [remote access](../reference/configuration.md#remote-access-and-the-api-token) and the code
- A file in [a format that plays](formats.md), of at most 500 MB

## Send it

In the app, open **Sources** and click **Open file**. You can choose several: the first one plays now and the others
follow it. In a browser on a computer you can also drop files on the page, which adds them to the queue. Keep the app
or the page open until they have arrived.

From a terminal on another computer, give the daemon's address and [the
code](../reference/configuration.md#remote-access-and-the-api-token):

```bash
export AUDIO_NINJA_TOKEN=…
audio-ninja --daemon http://192.168.1.20:8080 library upload "Low Water.flac" --play
```

Without `--play` the file is only stored; `--queue` adds it to the queue. Any program that can send an HTTP request can
do the same, with the file itself as the body:

```bash
curl -X POST "http://192.168.1.20:8080/api/v1/library/upload?name=song.flac" \
  -H "Authorization: Bearer $AUDIO_NINJA_TOKEN" -H "Content-Type: application/octet-stream" \
  --data-binary @song.flac
```

## Check it worked

The file is in the folder **Uploads** under **Sources → Music library**, and in `audio-ninja library list uploads`. If
the name was taken, it has a number: `song (2).flac`.

## Where uploads go, and for how long

:::caution[Uploads are not kept for ever]
A file is deleted 30 days after you sent it, or earlier when all of them together would take more than 5 GB: then the
oldest go first. Files in the queue, in a [playlist](playlists.md) or in the player stay. Put music that
you want to keep in a [music folder](music-library.md).
:::

Change that in the app under **Settings → Music library**, or with:

```bash
audio-ninja library uploads --keep-days 0                      # keep them until there is no room
audio-ninja library uploads --max-file 200 --max-total 20000   # in MB: one file, and all together
audio-ninja library uploads --accept off                       # take no files
audio-ninja library delete song.flac                           # delete one now
```

They are on the daemon's computer, in:

| System | Folder |
|---|---|
| Linux | `~/.local/share/audio-ninja/uploads`, or `$XDG_DATA_HOME/audio-ninja/uploads` |
| macOS | `~/Library/Application Support/audio-ninja/uploads` |
| Windows | `%LOCALAPPDATA%\audio-ninja\uploads` |

With `--config <FILE>` it is a folder called `uploads` next to that file. To use another one, name it in the
[setup file](../reference/configuration.md) while the daemon is stopped:

```toml
[library.uploads]
dir = "/mnt/big/audio-ninja-uploads"
```

It must be a new or an empty folder. The daemon deletes files there, so it refuses one that has other files in it.

## Who can send files

Whoever can control the daemon: anyone on its own computer, and other devices that have the code once remote access is
on. A file is kept only if its name ends in one of the [library's file types](music-library.md#what-you-see) and it
really opens as audio.

## If something is wrong

- **"This daemon takes no files"** → it was turned off → turn on **Settings → Music library → Take files sent from other
  devices**.
- **"the daemon keeps no setup file"** → it was started with `--no-config`, and then it has no folder for uploads →
  start it without that option.
- **"is not a file type that can be played"** → the name ends in something else, such as `.zip` → send the audio files
  themselves. Archives aren't unpacked.
- **"the uploads folder is full"** → everything in it is in the queue, in a playlist or
  playing → clear the queue, or allow more space.
