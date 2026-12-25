# Audio Codecs

What Audio Ninja can play today, and what is planned.

| Codec | Container | Status |
|-------|-----------|--------|
| PCM (integer and float) | WAV | Plays |
| FLAC | FLAC | Plays |
| IAMF (Opus, FLAC, LPCM inside) | `.iamf` | Decoder bundled, [not wired into playback yet](/processing/iamf_decoder.md) |
| Opus, Ogg Vorbis, MP3, AAC, ALAC | Various | Planned |

## Play a file

```bash
audio-ninja transport load-file /path/to/audio.flac
audio-ninja transport play
```

The path is read by the daemon, so it must exist on the daemon's computer. A file in a
format that isn't supported is refused with an error.

## See Also

- [IAMF Decoder](/processing/iamf_decoder.md)
- [Loudness Normalization](/processing/loudness.md)
- [Calibration Guide](/processing/calibration.md)
- [Configuration Guide](/guide/configuration.md)
