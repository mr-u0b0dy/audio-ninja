# audio-ninja-iamf

Safe Rust wrapper around the AOM IAMF reference decoder (libiamf), which is
vendored and built by [`audio-ninja-iamf-sys`](../iamf-sys).

```rust,no_run
use audio_ninja_iamf::{decode_all, DecoderConfig, SoundSystem};

let bytes = std::fs::read("music.iamf")?;
let config = DecoderConfig { layout: SoundSystem::Surround5_1, ..Default::default() };
let stream = decode_all::<i16>(&bytes, &config)?;
println!("{} frames, {} channels, {} Hz", stream.frames(), stream.channels, stream.sample_rate);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- `Decoder<i16>` / `Decoder<i32>`: streaming decoder (`configure`, `decode`,
  `flush`) for standalone IAMF bitstreams (`.iamf`). Input can arrive in pieces
  of any size.
- Output is interleaved PCM for one `SoundSystem` (stereo up to 22.2 and the
  IAMF extensions such as 7.1.4 and 9.1.6), at the stream's own sample rate by
  default.
- Opus, FLAC and LPCM streams decode; AAC-LC streams return
  `Error::UnsupportedCodec`.
- IAMF in MP4 needs a demuxer first; `audio-ninja`'s `FileDecoder` has one.

Tested against AOM's conformance vectors from libiamf v2.0.1: a few of them here
(`tests/data`), all 333 in `crates/core/tests/iamf_conformance_tests.rs`. Not for the
real-time audio thread: libiamf allocates while decoding.
