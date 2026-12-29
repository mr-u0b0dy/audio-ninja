---
title: Binaural rendering (headphones)
---

## Overview

With binaural rendering on, Audio Ninja plays each channel of the file from a
virtual loudspeaker in front of or around the listener. It mixes them down to two
ears, so stereo and surround mixes keep their direction on headphones.

```bash
audio-ninja processing set --binaural true
```

That changes what the daemon's own outputs play. To listen on headphones while the room's
speakers play on, start a [network speaker with `--mode
binaural`](../speakers/network-speakers.md#headphones-and-stereo-mixes) instead: it renders the
layout's speakers from where they stand, heights included, and leaves the room alone.

## How it works

Each ear hears each virtual speaker through a *spherical-head model* (the structural
model of Brown and Duda, 1998):

- **Interaural delay:** sound reaches the far ear later. The delay follows Woodworth's
  formula for an 8.75 cm head radius: about 0.27 ms for a speaker 30° to one side, and
  up to 0.66 ms.
- **Head shadow:** the head blocks high frequencies on the far side. A first-order
  filter per ear passes low frequencies unchanged. It boosts high frequencies up to
  +6 dB for sound arriving straight into the ear and cuts them down to −20 dB from the
  far side.

Virtual speaker directions of the usual channel orders:

| Channels | Virtual speakers |
|---|---|
| 1 | centre |
| 2 | L/R at ±30° |
| 3 | L, R, C |
| 4 | quad at ±45°, ±135° |
| 5 | L, R, C, surrounds at ±110° |
| 6 (5.1) | L, R, C, LFE, surrounds at ±110° |
| 8 (7.1) | L, R, C, LFE, backs at ±150°, sides at ±90° |

The channels of any other mix play from the place their label gives, such as 7.1.4 and the
layouts IAMF files are rendered to. Channels with no known place play from the centre. The
LFE goes to both ears at −6 dB. The limiter (`--headroom`) runs after the binaural mix.

An IAMF mix made for headphones plays as it is
(see [IAMF on headphones](../processing/iamf.md#headphones)).

## Limits

- There is no pinna (outer ear) or room model. Sources move clearly left and right,
  but front and back, elevation and the sense of sound outside the head are weak
  compared with measured HRTFs. No measured HRTF data is bundled. Loading measured
  ones (SOFA files) is planned: [roadmap](../todo/index.md) task I1.
- The headphone profiles (Flat, ClosedBack, OpenBack, IEM) are accepted but apply no
  equalization yet.

## Library use

```rust
use audio_ninja::hrtf::SphericalHeadVirtualizer;

let mut v = SphericalHeadVirtualizer::new(48_000);
let left = vec![0.5f32; 512];
let right = vec![0.0f32; 512];
// One slice per channel, in the orders above; call once per block.
let (left_ear, right_ear) = v.process(&[left, right]);
```

## See Also

- [VBAP (3D Panning)](vbap.md)
- [HOA (Ambisonics)](hoa.md)
- [Algorithm Comparison](comparison.md)
