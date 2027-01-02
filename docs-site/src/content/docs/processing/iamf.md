---
title: IAMF
---

IAMF is an open format for surround and 3D sound. A file holds sound for many speakers, or single sounds with a place
in the room, and Audio Ninja works out what each of your speakers has to play.

:::caution[Status: tested in simulation only]
It plays [the format's official test files](#checked-against-the-official-test-files) as their reference recordings have
them, by measurement. Nobody has listened to it on real speakers yet.
:::

## Play a file

An IAMF file plays like any other: from the [music library](../listen/music-library.md), with **Open file** in
**Sources**, or on the command line:

```bash
audio-ninja transport load-file /path/to/music.iamf
audio-ninja transport play
```

The first command says for which layout the file is played:

```text
Audio file loaded: /path/to/music.iamf
IAMF, rendered to 5.1.4
```

You can go to any place in it, and pause as usual. IAMF files show no artist or cover, and they don't play from a web
address.

## What it decodes

| In the file | Does it play? |
|---|---|
| IAMF by itself (`.iamf`), or as a track in an MP4 file, also a fragmented one | Yes |
| Sound stored as Opus, FLAC or LPCM | Yes |
| Sound stored as AAC-LC | No. The file is refused with an error that names AAC |
| Channels, ambisonics, and objects with a fixed or moving place | Yes |
| Several mixes in one file | Yes, [one at a time](#choosing-a-mix) |
| Several recordings one after another in one file | Only the first |

AAC is missing because the decoder needs the Fraunhofer FDK AAC library for it, whose licence doesn't fit this
[project's rules](../legal.md). A file that was cut off plays up to the cut.

## Fitted to your speakers

The file is worked out for the [layout](../room/preset-layouts.mdx) you use, while it plays. Change the layout, and it
goes on from the same place for the new one.

- **In a standard room** each speaker gets exactly what the format means for it: mono, stereo, 3.1.2, 5.1, 5.1.2,
  5.1.4, 7.1, 7.1.2, 7.1.4, 9.1.6 and 22.2. If the file was made for more speakers than you have, it is mixed down as
  the file itself describes. An object plays from the speakers around its place.
- **In any other room**, objects and ambisonics are worked out for the standard layout nearest to yours, and that is
  placed on your speakers [by position](../room/any-mix.md). A sound that moves can then be up to about 2 dB louder
  where two of those channels share one of your speakers.
- **Channels are never spread over more speakers** than they were made for. A 5.1 mix in a 7.1.4 room plays on the
  speakers where its channels belong.
- **Without a layout** it is worked out for the usual speakers of your output: stereo, 5.1 or 7.1.

### Choosing a mix

A file can hold several mixes, such as a film with and without a commentary. The one that fits your speakers best
plays. To choose, open **Sound** in the app and pick one under **IAMF mix**. On the command line, loading a file with
several lists them with their numbers, and `--mix` takes one:

```bash
audio-ninja transport load-file film.iamf
audio-ninja transport load-file film.iamf --mix 12
```

### Loudness

A file can say how loud each mix is. With [loudness normalisation](../sound/loudness.md) on, Audio Ninja uses that, so
the level is right from the first moment instead of settling over the first seconds. If the file doesn't say, or a
compression preset is on, the loudness is measured while it plays, as for other files. The decoder's own limiter is
off. Your headroom setting counts, as for everything else.

### Headphones

With headphones mode on, a mix that was made for headphones plays as it is, if the file has one. Otherwise every
channel gets a [virtual speaker](../sound/headphones.md) at its place, and objects are worked out for a virtual 7.1.4
room. Whether you hear heights above you depends on [whose ears](../sound/headphones.md#use-other-ears) it plays for. It
doesn't follow your head.

## Checked against the official test files

The Alliance for Open Media (AOM) makes both the format and the decoder that Audio Ninja has built in,
[libiamf](https://github.com/AOMediaCodec/libiamf). It publishes 333 test files, most with a recording of how they
should sound on one or more layouts. We play all those of version 2.0.1 and compare:

| Test files | Count | Result |
|---|---|---|
| Play, and match the reference on every speaker layout it has | 298 | 524 recordings, mono to 22.2 |
| Play, but AOM only recorded them for headphones | 11 | Not compared. AOM's headphone sound comes from a part we don't build |
| Have AAC sound | 6 | Refused, with an error that says so |
| Broken on purpose, so a player may refuse them | 18 | 8 play, 10 are refused, none does harm |

- **What "match" means**: AOM's own rule. The same length, rate and channels, and a difference that is at least 80 dB
  below the sound (PSNR), or 30 dB for Opus, which decodes a little differently in each version. AOM takes the average
  of the channels. We also want 60 dB from each channel, or 30 dB for Opus.
- **What is compared**: the decoder by itself, and the player as it runs in Audio Ninja, in a room of that layout.
- **Also checked**: the MP4 versions of each file play exactly like the plain one, and playback goes on correctly after
  a jump.
- **What it covers**: beds up to 22.2, ambisonics up to fourth order, fixed and moving objects, several mixes, layers,
  all three kinds of sound and all six IAMF profiles. In two files, one mix has more in it than its profile allows. It
  is left out, as IAMF asks.
- **What it doesn't**: rooms that aren't a standard layout, headphones, loudness normalisation, real speakers, and
  files made by other encoders.

The test files take 5 GB, so this isn't part of the normal tests. It runs by itself when the IAMF code changes. To run
it in the source folder, which takes a few minutes and the download:

```bash
crates/iamf-sys/scripts/fetch-vectors.sh /tmp/iamf-vectors
IAMF_VECTORS=/tmp/iamf-vectors \
CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_TEST_OPT_LEVEL=2 \
  cargo test -p audio-ninja --test iamf_conformance_tests -- --nocapture
```

## For developers

- [`crates/iamf`](../../../../../crates/iamf/README.md) is the decoder for Rust programs, with an example.
- [`crates/iamf-sys`](../../../../../crates/iamf-sys/README.md) has the C code, and says what you need to build it.
- [`VENDORED.md`](../../../../../crates/iamf-sys/VENDORED.md) lists the versions, our two changes to them, and the
  licences.
