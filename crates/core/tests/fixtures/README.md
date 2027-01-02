# Test fixtures

Half-second test tones (440 Hz left, 660 Hz right; the 5.1 Opus file has
440 Hz on the front channels only), made with FFmpeg's `sine` source for the
decoder and network-stream tests. They are generated audio, not recordings,
and are covered by the project's licence.

| File | Codec | Container |
|------|-------|-----------|
| `tone.mp3` | MP3 | raw MPEG audio |
| `tone.m4a` | AAC-LC | MP4 |
| `tone.aac` | AAC-LC | ADTS (how internet radio sends AAC) |
| `tone.ogg` | Vorbis | Ogg |
| `tone.opus` | Opus, stereo | Ogg |
| `tone-5.1.opus` | Opus, 5.1 (mapping family 1) | Ogg |
| `tone-alac.m4a` | ALAC | MP4 |
| `album-1`, `album-2`: `.mp3`, `.m4a`, `.ogg`, `.opus` | MP3, AAC-LC, Vorbis, Opus | one second of tone at half the level, cut in two files: after 20 000 frames at 44.1 kHz, or 22 000 at 48 kHz for Opus |
| `tagged.flac`, `.mp3`, `.m4a`, `.ogg` | FLAC, MP3, AAC-LC, Vorbis | with title, artist, album and track number tags |
| `cover.flac`, `.mp3`, `.m4a`, `.ogg` | the `tagged` files | with `cover.png` as the front cover; the FLAC and MP3 have a back cover before it |

`cover.png` is a plain blue square, added to the files with Mutagen.

Example: `ffmpeg -f lavfi -i sine=frequency=440:sample_rate=44100:duration=0.5 -f lavfi -i sine=frequency=660:sample_rate=44100:duration=0.5 -filter_complex "[0][1]amerge=inputs=2[a]" -map "[a]" -c:a libmp3lame -b:a 64k tone.mp3`

`bs2051-3.txt` holds the loudspeaker positions of ITU-R BS.2051-3, sound systems A to J, for
checking the preset layouts. Its head says where they were read.

`noise/` holds a recorded voice and recorded knocks, 16 kHz, for the noise reduction. Both are in the public domain or
CC0; `NOTICE` says where they are from.

`sofa/` holds 28 directions of the MIT KEMAR (see `src/hrtf/ears/README.md` and `NOTICE`), 200 samples each, written in
three ways: `netcdf.sofa` with the netCDF-4 library, `old-group.sofa` with h5py, and `newest.sofa` with h5py's
`libver="latest"`. In the last two the head stands at 2, −1, 0, and the first 20 samples are given as a delay; in the last
one it also looks 70° to the left and has its right ear first.
