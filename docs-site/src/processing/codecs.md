# Audio Codecs

What Audio Ninja can play today, and what is planned.

| Codec | Container | Status |
|-------|-----------|--------|
| PCM (integer and float) | WAV | Plays |
| FLAC | FLAC | Plays |
| MP3 | MP3 | Plays |
| AAC-LC | MP4 (`.m4a`), ADTS (`.aac`) | Plays (HE-AAC / AAC+ not supported) |
| Vorbis | Ogg | Plays |
| Opus (mono, stereo, up to 7.1) | Ogg | Plays |
| ALAC | MP4 (`.m4a`) | Plays |
| IAMF (Opus, FLAC, LPCM inside) | `.iamf`, MP4 | Plays; fitting it to your speakers is still to come ([details](/processing/iamf_decoder.md#playing-iamf-files)) |

Every format but IAMF also plays from an HTTP(S) or Icecast stream; see
[Internet radio and the play queue](/guide/streams-and-queue.md).

Everything but IAMF is decoded in pure Rust: symphonia (MPL-2.0) for everything but
Opus, and `opus-pure` (BSD-3-Clause) for Opus. AAC comes from symphonia's own AAC-LC
decoder; the Fraunhofer FDK AAC library is not used.

## Play a file

```bash
audio-ninja transport load-file /path/to/audio.flac
audio-ninja transport play
```

The path is read by the daemon, so it must exist on the daemon's computer. A file in a
format that isn't supported is refused with an error.

The daemon tells files apart by their contents, not their names: an IAMF stream or an
MP4 file with an IAMF track is played as IAMF whatever its extension.

## See Also

- [Internet radio and the play queue](/guide/streams-and-queue.md)
- [IAMF Decoder](/processing/iamf_decoder.md)
- [Loudness Normalization](/processing/loudness.md)
- [Calibration Guide](/processing/calibration.md)
- [Configuration Guide](/guide/configuration.md)
