# IAMF Decoder (libiamf)

Audio Ninja decodes IAMF with [AOM libiamf](https://github.com/AOMediaCodec/libiamf),
the reference decoder published by the Alliance for Open Media. It is vendored in
the repository and built from source by `cargo build` on Linux, macOS and Windows.

::: warning Not wired into playback yet
This page covers the decoder library (roadmap phase B1). IAMF files are not yet a
playable source in the daemon; that is phase B2, and rendering to your speaker
layout is phase B3.
:::

## What it decodes

| Feature | Status |
|---------|--------|
| Standalone IAMF bitstreams (`.iamf`) | Yes |
| IAMF in MP4 | Needs a demuxer first (phase B2) |
| Opus audio elements | Yes |
| FLAC audio elements | Yes |
| LPCM audio elements | Yes |
| AAC-LC audio elements | No: the stream is refused with an "unsupported codec" error |
| Channel-based, scene-based (ambisonics) and object-based elements | Rendered by libiamf |
| Output layouts | Mono, stereo, 5.1, 5.1.2, 5.1.4, 7.1, 7.1.2, 7.1.4, 3.1.2, 9.1.4, 9.1.6, 7.1.5.4, 22.2 and ITU-R BS.2051 systems E and F |
| Binaural output from libiamf | No: libiamf's binaural renderer is not built |
| Loudness normalisation, peak limiter, mix presentation choice | Yes, as decoder settings |

AAC-LC is missing because libiamf decodes it with the Fraunhofer FDK AAC library,
whose licence is not compatible with the project's licence policy.

Checked against AOM conformance vectors in CI (`crates/iamf/tests`): the LPCM and
FLAC vectors decode bit-exact; the Opus vector is within the AOM test harness's
PSNR threshold. The full conformance suite is phase B4.

## Build requirements

In addition to Rust:

- CMake 3.16 or later
- A C compiler: GCC or Clang on Linux, the Xcode command-line tools on macOS,
  Visual Studio 2022 Build Tools on Windows

The first build compiles about 300 C files (libiamf, its renderer, Opus and
libFLAC) and takes a minute or two; later builds reuse the result. No network
access or libclang is needed.

## For developers

Two crates:

- `crates/iamf-sys` (`audio-ninja-iamf-sys`): the vendored C sources, our CMake
  file and checked-in raw bindings.
- `crates/iamf` (`audio-ninja-iamf`): the safe API.

```rust
use audio_ninja_iamf::{Configure, Decoder, DecoderConfig, SoundSystem};

let config = DecoderConfig {
    layout: SoundSystem::Surround7_1_4,
    peak_limiter_db: None,
    ..Default::default()
};
let mut decoder = Decoder::<i32>::new(&config)?;

// Feed bytes as they arrive until the descriptors are parsed...
let mut input: Vec<u8> = read_some_bytes();
loop {
    match decoder.configure(&input)? {
        Configure::Ready { consumed } => { input.drain(..consumed); break; }
        Configure::NeedMoreData { consumed } => {
            input.drain(..consumed);
            input.extend(read_some_bytes());
        }
    }
}

// ...then decode frames into an interleaved buffer.
let mut pcm = vec![0i32; decoder.frame_buffer_len()?];
let got = decoder.decode(&input, &mut pcm)?;
input.drain(..got.consumed);
let frame = &pcm[..got.frames * decoder.channels()];
```

- Output is interleaved `i16` or `i32` PCM at the stream's own sample rate,
  or at a fixed rate with `OutputRate::Hz(48_000)`.
- `decode_all` decodes a whole stream held in memory.
- The decoder allocates, so keep it off the real-time audio thread.

Vendored versions, licences and how to update them are in
`crates/iamf-sys/VENDORED.md`. Licence notices for binary packages are in the
repository's `NOTICE` file.

## See Also

- [Audio Codecs](/processing/codecs.md)
- [Codec Integration](/processing/codec_integration.md)
