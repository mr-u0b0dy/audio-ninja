---
redirectFrom: /processing/iamf_decoder.html
---

# IAMF

Audio Ninja decodes IAMF with [AOM libiamf](https://github.com/AOMediaCodec/libiamf),
the reference decoder published by the Alliance for Open Media. It is vendored in
the repository and built from source by `cargo build` on Linux, macOS and Windows.

Every official test stream that can be compared on speakers plays like its reference;
streams with AAC audio are refused. [What was compared](#checked-against-the-official-test-files)
says exactly what that covers. Nobody has listened to it on real speakers yet.

## What it decodes

| Feature | Status |
|---------|--------|
| Standalone IAMF bitstreams (`.iamf`) | Yes |
| IAMF in MP4 (plain and fragmented) | Yes |
| Opus audio elements | Yes |
| FLAC audio elements | Yes |
| LPCM audio elements | Yes |
| AAC-LC audio elements | No: the stream is refused with an "unsupported codec" error |
| Channel-based, scene-based (ambisonics) and object-based elements | Rendered by libiamf to the layout nearest to yours |
| Output layouts | Mono, stereo, 5.1, 5.1.2, 5.1.4, 7.1, 7.1.2, 7.1.4, 3.1.2, 9.1.4, 9.1.6, 7.1.5.4, 22.2 and ITU-R BS.2051 systems E and F |
| Binaural output from libiamf | No: libiamf's binaural renderer is not built. Headphones use the engine's [own model](../spatial/hrtf.md); mixes made for headphones play as they are |
| Loudness normalisation, peak limiter, mix presentation choice | Yes, as decoder settings |

AAC-LC is missing because libiamf decodes it with the Fraunhofer FDK AAC library,
whose licence is not compatible with the project's licence policy.

## Checked against the official test files

AOM publishes 333 test streams with libiamf, most with a recording of how they should sound
on one or more speaker layouts. We play all of them (libiamf v2.0.1's set) and compare:

| Test streams | Count | Result |
|---|---|---|
| Play, and match the reference on every speaker layout it has | 298 | 524 recordings, mono to 22.2 |
| Play, but AOM only recorded them for headphones | 11 | Not compared: AOM's headphone sound comes from a renderer we don't build |
| Have AAC audio | 6 | Refused, with an error that says so |
| Broken on purpose, so a player may refuse them | 18 | 8 play, 10 are refused; none does harm |

- **What "match" means**: AOM's own rule. Same length, rate and channels, and a signal-to-error
  ratio (PSNR) of 80 dB or better, 30 dB with Opus, which decodes a little differently in each
  version. AOM averages it over the channels; we also want 60 dB (30 dB with Opus) from
  each channel.
- **What is compared**: the decoder by itself, and the player as it runs in Audio Ninja: the
  file opened, the mix chosen, rendered for a room of that layout and placed on its speakers.
- **Also checked, without a recording**: both MP4 versions of each stream play exactly like the
  plain one, and playback goes on correctly after a seek.
- **What it covers**: beds up to 22.2, ambisonics up to fourth order, fixed and moving objects,
  several mixes, scalable layers, LPCM, FLAC and Opus, and all six IAMF profiles. In two streams
  one mix has more elements than its profile allows; it is left out, as IAMF asks.
- **What it doesn't**: rooms that are not a standard layout, headphones, loudness normalisation,
  real speakers, and streams made by other encoders.

The files take 5 GB, so this doesn't run with the normal tests. It runs in its own job when
the IAMF code changes. To run it yourself (about two minutes plus the download):

```bash
crates/iamf-sys/scripts/fetch-vectors.sh /tmp/iamf-vectors
IAMF_VECTORS=/tmp/iamf-vectors \
CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_TEST_OPT_LEVEL=2 \
  cargo test -p audio-ninja --test iamf_conformance_tests -- --nocapture
```

## Playing IAMF files

Load an IAMF file like any other:

```bash
audio-ninja transport load-file /path/to/music.iamf
audio-ninja transport play
```

- **Files**: standalone IAMF streams, and MP4 files with an IAMF track, plain or
  fragmented. The daemon looks at the contents, so the extension doesn't matter.
  `codec` in the load response reads `iamf/opus`, `iamf/flac` or `iamf/lpcm`.
- **Your speakers**: see [below](#fitted-to-your-speakers).
- **Length and position**: exact. The length counts the samples the stream says
  to trim at its start and end.
- **Seek**: supported and sample-accurate. libiamf can't seek, so a seek starts a
  fresh decoder a little before the target and drops the audio up to it; for Opus
  that is about 240 ms of extra decoding.
- **Peaks**: libiamf's own peak limiter is off; the engine's headroom setting applies
  as for other files.
- **Not played**: streams with AAC-LC audio are refused with an error that names
  AAC. A file cut off part way plays up to the cut, and one with several sequences one after
  another plays the first.

## Fitted to your speakers

An IAMF file holds channel beds, ambisonics and objects with a position. They are rendered
when the file plays, for the [layout](../guide/preset-layouts.md) you have set:

- **A standard room** (stereo, 5.1, 5.1.2, 5.1.4, 7.1, 7.1.2, 7.1.4, 9.1.6, 22.2 and so on)
  gets exactly its layout. A 7.1.4 bed on 5.1 or stereo is mixed down the way the file
  describes. An object plays from the speakers around its position.
- **Any other room**: objects and ambisonics are rendered to the standard layout nearest to
  your speakers, and that is placed on them [by position](../spatial/position.md). Beds are
  placed by position as they were made. A sound that moves between two rendered channels can
  then be up to about 2 dB louder where both share one of your speakers.
- **Without a layout**, the file is rendered for the speakers the output usually has: stereo,
  5.1 or 7.1.

Changing the layout while a file plays renders it anew from the same place. `layout` under
`iamf` in the load response and in the playback status says what is being rendered.

### Choosing a mix

A file can hold several mixes (*mix presentations*), such as a film and the same film with a
commentary. The one that fits your speakers best plays by default. To choose:

```bash
audio-ninja transport load-file film.iamf            # lists the mixes, if there are several
audio-ninja transport load-file film.iamf --mix 12
```

### Loudness

Each mix says how loud it is on common layouts. With [loudness normalisation](./loudness.md)
on, that value sets the gain, so it is right from the first sample instead of settling over
the first seconds. If the file doesn't say, or a compression preset is on, the loudness is
measured while playing, as for other files.

### Headphones

With binaural processing on, a mix made for headphones plays as it is if the file has one.
Otherwise every channel gets a virtual speaker at its place, heights included (they are
placed to the side, but don't sound as if they came from above). Objects are rendered
through a virtual 7.1.4 room. Head tracking is not supported.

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

Vendored versions, our one patch, licences and how to update them are in
`crates/iamf-sys/VENDORED.md`. Licence notices for binary packages are in the
repository's `NOTICE` file.

## See Also

- [Audio Codecs](/processing/codecs.md)
