---
title: Audio formats
---

The files and streams that Audio Ninja plays.

:::caution[Status: tested in simulation only]
A test plays a file of every format whenever the code changes. Nobody has listened to them on real speakers yet.
:::

| Format | Usual file names | From a file | From a web address |
|---|---|---|---|
| WAV, integer or floating point | `.wav` | Yes | Yes |
| FLAC | `.flac` | Yes | Yes |
| MP3 | `.mp3` | Yes | Yes |
| AAC-LC | `.m4a`, `.mp4`, `.aac` | Yes | Yes. `.m4a` and `.mp4` only [with the index first](#m4a-and-mp4-from-a-web-address) |
| Apple Lossless (ALAC) | `.m4a` | Yes | Only with the index first |
| Ogg Vorbis | `.ogg`, `.oga` | Yes | Yes |
| Opus, mono to 7.1 | `.opus`, `.ogg` | Yes | Yes |
| [IAMF](../processing/iamf.md) with Opus, FLAC or LPCM inside | `.iamf`, `.mp4` | Yes | No |

Audio Ninja goes by what is in the file, not by its name. A surround file plays each channel
[where it belongs](../room/any-mix.md).

## What doesn't play

- **HE-AAC**, also called AAC+ or `aacp`, which many radio stations use. It is refused, or plays without its high
  frequencies.
- **IAMF with AAC inside.** It is refused with an error that says so.
- **Playlist files** on a disk. The [web address](streams-and-queue.md#playlist-links) of an `.m3u` or `.pls` works.
- **HLS**, the streams whose address ends in `.m3u8`.
- **Dolby and DTS formats.** [Legal](../legal.md) says why.

A file that can't be played is refused with an error when you load it.

## M4A and MP4 from a web address

These files have an index. Many have it at the end, and then they can't play while they are still arriving: loading one
fails with "missing moov atom". Play such a file from disk or [send it](send-files.md), or move its index to the start:

```bash
ffmpeg -i song.m4a -c copy -movflags +faststart song-web.m4a
```

## What decodes them

[Symphonia](https://github.com/pdeljanov/Symphonia) (MPL-2.0) decodes everything but Opus and IAMF. Opus is decoded by
`opus-pure` (BSD-3-Clause), and IAMF by [AOM's libiamf](../processing/iamf.md). For AAC that is Symphonia's own AAC-LC
decoder; the Fraunhofer FDK AAC library isn't used.
