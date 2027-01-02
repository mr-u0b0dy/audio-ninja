---
title: Use the library
---

What the Rust library behind Audio Ninja offers for placing and processing sound, for people who write a program of
their own. Without one, you don't need this page.

The crate is `audio-ninja`, in [`crates/core`](https://github.com/mr-u0b0dy/audio-ninja/tree/main/crates/core). It
isn't on crates.io, and its functions can still change from one day to the next:

```toml
[dependencies]
audio-ninja = { git = "https://github.com/mr-u0b0dy/audio-ninja" }
```

Building it needs a C compiler and CMake, for the IAMF decoder. `default-features = false` leaves that out.

## Modules

| Module | What it does | Does the player use it? | Angles to the left are |
|---|---|---|---|
| `spatial` | Places channels on the speakers of a room, by position | Yes | negative, but `M+030` is left |
| `hrtf::Virtualizer` | [Headphone sound](headphone-model.md), with measured ears or a simple model | Yes | positive |
| `bass` | Crossovers and the LFE | Yes | |
| `loudness` | BS.1770 loudness, compression, limiter | Yes | |
| `render::ReferenceRenderer` | The first six [steps](processing-order.md) in one | Yes | |
| `tone` | Bass, treble and the equalizer | Yes | |
| `vbap` | Pans one sound between three speakers, heights included | No | positive |
| `hoa` | Decodes ambisonics for speakers | No | positive, except in its ready-made layouts |

## Place channels on a room

```rust
use audio_ninja::presets::layout_from_name;
use audio_ninja::spatial::{labels_for_count, PositionMap, Spread};
use audio_ninja::AudioBlock;

fn main() {
    let room = layout_from_name("5.1.2").expect("a preset");
    let content = labels_for_count(8).expect("7.1");
    let map = PositionMap::new(&content, &room.speakers, Spread::Front);

    // One block: a channel of samples for each channel of the content.
    let film = AudioBlock { sample_rate: 48_000, channels: vec![vec![0.1; 1024]; 8] };
    let mut out = AudioBlock::silence(room.speakers.len(), 1024, 48_000);
    map.process(&film, &mut out);
    assert_eq!(out.channels.len(), room.speakers.len());
}
```

## Headphones

```rust
use audio_ninja::hrtf::{Head, Virtualizer};

fn main() {
    let mut head = Virtualizer::new(&Head::standard(), 48_000);
    let left = vec![0.5f32; 512];
    let right = vec![0.0f32; 512];
    // Call it again with the next block: it remembers where it was.
    let (left_ear, right_ear) = head.process(&[left, right]);
    println!("{} {}", left_ear.len(), right_ear.len());
}
```

The channels are in the order of WAV files. `for_speakers` places them as you say. `Ears::from_sofa` reads other ears from
a SOFA file, and `Head::Sphere` is the simple model.

## VBAP

`Vbap3D` finds the three speakers around a direction and says how loud each has to be. The squares of the gains add up
to 1.

```rust
use audio_ninja::vbap::{create_7_1_4_layout, Vbap3D, Vec3};

fn main() {
    let panner = Vbap3D::new(create_7_1_4_layout());
    // 30° to the left and 15° up; the 1.0 is the distance, which changes nothing.
    let gains = panner.render(&Vec3::from_spherical(30.0, 15.0, 1.0));
    assert!(gains[0] > gains[2], "front left is louder than the centre");
}
```

- **Every direction plays.** When no three speakers surround it, as always in stereo, and in 5.1 for everything above
  ear level, the sound comes from the nearest point between two speakers, or from the nearest speaker.
- **Four speakers in a square**, such as the four at the top of 7.1.4, can all play at once.
- `create_stereo_layout`, `create_5_1_layout` and `create_7_1_4_layout` are ready. Their LFE is a speaker like the
  others.

## Ambisonics (HOA)

`HoaDecoder` turns ambisonics into speaker channels. It takes first to third order: 4, 9 or 16 channels, in
ACN order (W, Y, Z, X and so on) with N3D levels.

```rust
use audio_ninja::hoa::{AmbisonicOrder, DecodingMode, HoaDecoder, HoaSpeaker};

fn main() {
    // Angles to the left are positive here.
    let angles = [45.0, -45.0, 135.0, -135.0];
    let speakers = angles.iter().enumerate().map(|(i, a)| HoaSpeaker::new(i, *a, 0.0)).collect();
    let decoder = HoaDecoder::new(AmbisonicOrder::FIRST, DecodingMode::Basic, speakers);
    // One sample of W, Y, Z and X, with the sound straight to the left: √3 is N3D.
    let out = decoder.decode(&[1.0, 1.732, 0.0, 0.0]);
    assert!(out[0] > out[1] && out[2] > out[3]);
}
```

- **SN3D levels**, which AmbiX files have, need a factor first: √3 for channels 2 to 4, √5 for 5 to 9 and √7 for the
  others.
- **Ready-made layouts** are there too, such as `create_5_1_hoa_layout`.
- **The modes `MaxRE` and `InPhase`** use simplified weights.
- It works best with speakers evenly around you.
