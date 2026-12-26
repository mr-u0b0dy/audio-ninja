# Report: B4 IAMF conformance + docs

- **Plan**: [B4-iamf-conformance.plan.md](../plans/completed/B4-iamf-conformance.plan.md)
- **Branch**: `feat/B4-iamf-conformance`
- **Status**: built; compared with AOM's reference renders by computer, heard by nobody

## Result
libiamf v2.0.1's `tests/`, 333 streams:

| Streams | Count |
|---|---|
| Should play and match every speaker reference | 298 (524 renders) |
| Should play and do, with headphone references only (not compared) | 11 |
| AAC-LC, refused | 6 |
| Need not play: 8 play, 10 are refused, none crashes | 18 |

Before the fixes below, 294 of the 298 played in full; the other four are named there.
Lowest scores: 31 dB with Opus (30 wanted), 62 dB in one channel with LPCM (`test_000086`, a
scalable 5.1.2 bed, 82 dB on average; libiamf by itself gives the same).

## Bugs found and fixed
1. **Decoders shared state (libiamf)**: oar keeps pointers into the newest downmixer in static
   tables. A second decoder changed the first one's downmix, and closing it left the first
   reading freed memory. Seen as a vector that failed about one run in five, on a different
   path each time. The app has two decoders open when it scans a library or loads the next file
   during playback. Fixed by a patch to the vendored source (`crates/iamf-sys/patches`), with a
   test that fails without it. A second global, used when object renderers are set up, is now per
   thread.
2. **Reserved and metadata OBUs ended the descriptors**: `test_000116`, `000501` and `000849` were
   refused as standalone files (their MP4 versions played).
3. **A temporal delimiter's flag was read as trimming**: it means "not a key frame" there.
   `test_000850` ended after 1024 of 24 576 frames.
4. **Seeking to a unit that is not a key frame**: libiamf drops audio until the next key frame, so
   playback after a seek was out of place. A seek now starts at the key frame before; in MP4 that is
   read from `stss` and the fragments' sample flags.

## Decisions and deviations
- **The vendored source is no longer unmodified.** The alternative, one decoder at a time in the
  whole process, would block a library scan while music plays.
- **References named in no description are not used** (5 of 560 files, left over in `test_000618`,
  `000704` and `000711`).
- **Mix 42 of `test_000710` and `000711`** exceeds its profile and has to be ignored; AOM's
  script leaves it out as well.
- **`iamf_decoder.md` is now `iamf.md`**, as the card names it; the old address redirects.
- **Outside the card's list**: the decoder fixes, `CONTRIBUTING.md`, `NOTICE`.

## Not compared
Headphones (AOM's references come from its own binaural renderer, which we don't build), rooms
that are no standard layout, loudness normalisation, real speakers, streams from other encoders.

## Follow-ups
- Report the shared state to AOMediaCodec/oar (needs the maintainer's word: a public issue).
- **A6**: oar's `convex_hull.c` says it comes from GeeksforGeeks. AOM ships it under its BSD
  licence, but the origin should be looked at in the licence audit.
- AAC-LC in IAMF needs a decoder with a permissive licence.

## Licensing
No new dependencies. One more AOM vector committed (`test_000116.iamf`, BSD-3-Clause-Clear, as
the others). The patch is a change to BSD-3-Clause-Clear code, noted in `NOTICE` and `VENDORED.md`.
