---
title: Music library and uploads
---

Browse the music that is on the daemon's computer from anywhere, play a track or a whole
folder, and send it a file from another computer, a phone or a web page.

:::caution[Experimental]
The library is tested in simulation only. The app browses, plays and queues it and sends
files, under [Sources](../get-started/the-app.md#sources). Its folders and the upload limits are in
[Settings](../get-started/the-app.md#settings). The commands below and the
[API](../api/reference.md#music-library) do the same.
:::

## Add your music folders

```bash
audio-ninja library add ~/Music
audio-ninja library add /mnt/nas/albums --name "NAS"
audio-ninja library folders
```

The folders are on the daemon's computer. If the daemon runs on another one, give the full
path as it is there. `library folders` lists each folder with its id, which starts the path
of everything in it, and `library remove <id>` takes a folder out again. Its files stay
where they are.

Audio Ninja only reads these folders. It never changes, moves or deletes anything in them. It
refuses a whole drive, and a folder inside or around one that is already in the library.

## Browse and play

```bash
audio-ninja library list                       # your folders
audio-ninja library list music                 # what is in one
audio-ninja library queue "music/An Album"     # add the album to the queue
audio-ninja library queue "music/An Album/01 Song.flac" --play
```

Queueing a folder adds every track in it and in the folders inside it, in name order (2
comes before 10), up to 1000 at a time. The [play queue](streams-and-queue.md#the-play-queue)
does the rest.

- **Shown**: `.wav`, `.flac`, `.mp3`, `.m4a`, `.mp4`, `.aac`, `.ogg`, `.oga`, `.opus` and
  `.iamf` files, and the folders they are in.
- **Not shown**: hidden files and folders (names that start with a dot), other file types,
  names that are not valid text, and links that lead out of the folder.
- **Tags**: title, artist, album and track number come from the file; without a title, the
  file's name is used. IAMF files have no tags yet. The daemon reads tags in the background
  when it starts, and reads a folder's new files when you open it.

- **Covers**: the picture in the file shows while the track plays, if it is a JPEG, PNG or WebP of at
  most 8 MB and 5000 pixels a side. Pictures next to the file, such as `cover.jpg`, are not used.

A folder on a drive that isn't plugged in shows as not available and comes back with the
drive.

## Send a file to the daemon

In the app, click **Open file** in **Sources**. From a terminal:

```bash
audio-ninja library upload "Low Water.flac" --play
```

From a web page or any HTTP client, send the file itself as the request's body:

```bash
curl -X POST "http://192.168.1.10:8080/api/v1/library/upload?name=song.flac" \
  -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/octet-stream" \
  --data-binary @song.flac
```

The file goes to the uploads folder, which the library shows as **Uploads**. It is kept only
if it is one of the file types above and really opens as audio; archives such as `.zip` are
refused, not unpacked. A name that is taken gets a number.

### Who can upload

The same people who can control the daemon: anyone on its own computer, and other devices
that have the [API token](../reference/configuration.md#remote-access-and-the-api-token), once you turn
remote access on. Without the token, nobody else can browse or upload.

### Where uploads go, and for how long

| Platform | Uploads folder |
|---|---|
| Linux | `~/.local/share/audio-ninja/uploads` (or `$XDG_DATA_HOME/audio-ninja/uploads`) |
| macOS | `~/Library/Application Support/audio-ninja/uploads` |
| Windows | `%LOCALAPPDATA%\audio-ninja\uploads` |

With `--config <FILE>` it is a folder called `uploads` next to that file, and with
`--no-config` there are no uploads.

:::caution[Uploads are not kept for ever]
An upload is deleted after 30 days, or earlier when the folder would grow past 5 GB: then the
oldest go first. Files that are in the queue or loaded in the player stay. Keep music you want
to have for good in a library folder.
:::

Change the limits with:

```bash
audio-ninja library uploads --keep-days 0        # keep them until there is no room
audio-ninja library uploads --max-file 200 --max-total 20000   # in MB
audio-ninja library uploads --accept off         # refuse uploads
audio-ninja library delete song.flac             # delete one now
```

One file can be up to 500 MB unless you change it.

## In the setup file

You can also write the library in the [setup file](../reference/configuration.md#the-setup-file) while the
daemon is stopped. Only `path` is needed for a folder:

```toml
[[library.folders]]
path = "/home/me/Music"

[library.uploads]
keep_days = 0
dir = "/mnt/big/audio-ninja-uploads"
```

`dir` moves the uploads folder, and can be set only here. It must be a new or empty folder:
because the daemon deletes files there, it refuses one that has other files in it.

## See also

- [Internet radio and the play queue](streams-and-queue.md)
- [Supported formats](formats.md)
- [Configuration](../reference/configuration.md)
