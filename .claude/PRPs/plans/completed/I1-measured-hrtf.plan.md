# Plan: I1 measured HRTF (SOFA)

Headphones mode places sound with measured ears instead of a formula for a ball. One set is included, and a person can
load their own SOFA file.

## Steps

1. **Read SOFA files** (`crates/core/src/hrtf/hdf5.rs`, `sofa.rs`): the part of HDF5 that the netCDF-4 library and the
   usual SOFA tools write, in safe Rust, with every address and size checked and the work limited. No C library, because
   the files come from strangers.
2. **Keep what playing needs** (`ears.rs`): level of each frequency and delay between the ears, diffuse-field equalized,
   for at most 2500 directions. The same small file format for the included set and for a person's own.
3. **Between directions**: the triangle of measured directions around it, levels in dB and delays mixed by their shares.
4. **Play** (`measured.rs`): minimum phase and delay, all channels in one overlap-add convolution, any block size, and a
   fade when the room turns.
5. **Engine, API, command line, app**: the processing setting `ears`, `/api/v1/processing/ears`, **Ears for headphones**
   under Sound. Setup files without it load with the measured set.
6. **Tests**: the included set against its source, interpolation by leaving directions out, front, back and height
   against the formula, three ways of writing a SOFA file, and damaged files.

## Not in it

Room echoes, head tracking, correction for a model of headphones, and choosing ears for each listener.
