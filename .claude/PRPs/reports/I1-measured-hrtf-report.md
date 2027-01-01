# Report: I1 measured HRTF (SOFA)

- **Plan**: [I1-measured-hrtf.plan.md](../plans/completed/I1-measured-hrtf.plan.md)
- **Branch**: `feat/I1-measured-hrtf`
- **Status**: built, and tested by calculation. Nobody has listened to it yet.

## What was built

- **`crates/core/src/hrtf/`**: `hdf5.rs` and `sofa.rs` read SOFA files, `ears.rs` keeps and interpolates them,
  `measured.rs` plays. `hrtf::Virtualizer` is either this or the old `SphericalHeadVirtualizer`.
- **The setting `ears`** (`measured`, `own`, `model`), `/api/v1/processing/ears`, `audio-ninja processing ears`, and
  **Ears for headphones** in the Sound view. It holds for Headphones mode and for every network speaker and phone that asks
  for a headphone mix. Older setup files load with `measured`.
- **Gone**: `HrtfDatabase`, `HrtfDataset`, `BinauralRenderer` and their example. Their "KEMAR" was made up, and only
  tests used it.

## The included ears

MIT's KEMAR with normal ears (Gardner and Martin, 1994), 710 directions from −40° to 90°. Terms, read at
<https://sound.media.mit.edu/resources/KEMAR.html> on 2027-01-01: "provided free with no restrictions on use, provided the
authors are cited when the data is used in any research or commercial application". They are in `NOTICE`, the docs and
`THIRD-PARTY-LICENSES.txt`. 378 kB inside the program; nothing is downloaded. `crates/core/src/hrtf/ears/README.md` says
which file it was made from.

The SADIE II database (Apache-2.0) is newer and finer. The place it is published at couldn't be reached from where this
was built, so it isn't the default, but one of its files is among those tried below.

## What was tested

| Asked for | Result |
|---|---|
| Interpolation | Every seventh direction left out and worked out from its neighbours: off by 0.7 dB and 2 µs on average; the nearest direction alone is off by 1.4 dB. Around the head in steps of 1°, no step over 2 dB on average or 30 µs |
| The included set against its source | Delay between the ears and level at 30°, compared with a calculation in Python from the SOFA file: 238 and 249 µs, and within 1 dB at 1 and 4 kHz |
| Better than the formula where that can be measured | Front and back differ by 6 dB on average from 1 to 16 kHz (the formula: 0), straight ahead and 45° above it by 8 dB |
| As loud as the formula | Within 1 dB for each channel of 7.1, for noise with as much bass as music |
| SOFA files | 15 published files (MIT, CIPIC, LISTEN, ARI, SADIE II, TH Köln, TU Berlin, Mesh2HRTF, Genelec and others), read by hand. In the tests: three small ones, written by netCDF-4, by h5py, and by h5py as the newest HDF5 |
| Damaged and hostile files | 23 files that once crashed another reader, by hand; in the tests, 600 files with random changes (20,000 in a release build): an error or ears, never a panic |

The published files and the 23 come from the test folder of libmysofa. They aren't in this repository, because some of
them may not be passed on.

## Cost

`cargo bench -p audio-ninja --bench main_benchmarks -- listener`, one core of a cloud x86-64 machine, a block of 1024
frames (21.3 ms at 48 kHz) of 7.1.4:

| Mix | Time per block | Share of a core |
|---|---|---|
| The formula | 154 µs | 0.7 % |
| Measured ears | 25 µs | 0.1 % |

All channels share one transform back, so more of them cost little. It wasn't run on a Raspberry Pi, but it is less work
than what it replaces. Loading a SOFA file of 1250 directions took 80 ms on the same machine. Memory: 0.4 MB for the
included set, and up to some hundred MB for a few seconds while a large SOFA file is read. At 192 kHz, stereo costs about
the same as the formula.

## Decisions

- **Measured ears are the default**, also for existing setups. It is what the setting is for, and the formula is one
  choice away.
- **No C library for HDF5.** libmysofa and libhdf5 have had memory errors with damaged files, and the files come from
  strangers. The reader here refuses what it doesn't know by name.
- **Only levels and delays are kept**, not the responses. A person's own set takes 1.3 MB at most, is read at once at the
  start, and works at every sample rate without resampling.
- **The sound is 0.5 ms and 12 samples later** than without, so that both ears can be earlier or later than the middle of
  the head.
- **Reset to defaults leaves the ears**, because they are about a person.

## Dependencies and licences

`flate2` (MIT or Apache-2.0) in the core library. It was in the tree already.

## Needs a human

- Listen, and compare the two. Front and back depend on the listener's own ears.
- The cost on a Raspberry Pi.
