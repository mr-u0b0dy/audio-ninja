# Report: B3 IAMF render to the user's own speakers

- **Plan**: [B3-iamf-render.plan.md](../plans/completed/B3-iamf-render.plan.md)
- **Branch**: `feat/B3-iamf-render`
- **Status**: built and tested in simulation only (generated streams, AOM vectors, null outputs;
  nobody has listened to it)

## What was built

- `crates/core/src/decode/iamf/target.rs`: which standard layout libiamf renders to for a room.
- `crates/core/src/decode/iamf/mix.rs`: names and loudness from the Mix Presentation OBUs, which
  libiamf reads but does not report.
- `FileDecoder::set_room(speakers, headphones)` and `set_mix(id)`; `MediaInfo.iamf`
  (`IamfInfo`: layout, mix playing, its loudness, every mix with its names). Both restart the
  decoder at the current position, sample-exact.
- `ReferenceRenderer::set_content(Content)`: channel labels, known loudness, "made for
  headphones". Loudness weights and virtual speakers go by label.
- `LoudnessNormalizer::set_programme_loudness`: the gain is right from the first sample.
- Engine: `place_session` renders the file for the speakers it is about to place it on, so
  layout switches, outputs without a layout and the headphones setting all follow.
- API: `mix_presentation_id` in `POST /transport/load-file`; `iamf` in its response and in
  `GET /transport/playback-status` (and the `transport` event). CLI: `load-file --mix`.
- `crates/iamf/tests/common/iamf_writer.rs`: a test-only writer for LPCM beds, objects,
  ambisonics and mixes.
- Docs: IAMF page, position, headphones, loudness, codecs, CLI, API reference, OpenAPI and UI
  types, home pages, README note, CHANGELOG, PRD row.

## "Done when" check

| Item | Evidence |
|---|---|
| Channel mapping for 2.0, 5.1, 7.1.4 | `a_7_1_4_bed_plays_unchanged_on_7_1_4`, `a_7_1_4_bed_folds_onto_5_1_and_stereo`, `a_smaller_bed_is_placed_by_position` (`crates/core/tests/iamf_render_tests.rs`) |
| Objects pan to expected speakers | `objects_pan_to_the_expected_speakers` (2.0, 5.1, 7.1.4, 9.1.6, 22.2, energy within 5 %), `objects_find_speakers_that_stand_elsewhere` (a 5.1 room turned by 8°, quad), `an_object_at_a_speaker_plays_from_it` (`crates/iamf/tests/render.rs`) |
| Scope: ambisonics | `ambisonics_keep_their_direction` |
| Scope: mix presentations | `the_mix_follows_the_room_and_reports_its_loudness`, `a_named_mix_stays_chosen`, `a_mix_presentation_can_be_chosen` (API) |
| Scope: loudness metadata | `test_known_loudness_is_used_unless_compressed`, `test_iamf_loudness_metadata_sets_the_gain_at_once` (engine) |
| Scope: binaural | `test_headphones_place_every_channel_of_7_1_4`, `test_a_mix_made_for_headphones_passes_through` |
| Through the engine | `test_iamf_object_follows_the_layout`: 7.1, switch to 5.1 while playing, then headphones |

## Decisions and deviations

- **libiamf renders, `PositionMap` fits the rest** (the card asks to pick one; reasons in the
  plan). The repo's VBAP and HOA renderers are not used for IAMF.
- **Beds in a room that is not standard are decoded as they were made** and placed by position;
  only a smaller standard room gets the downmix the stream describes. Nothing is rendered to
  more channels than the bed has, so `spread` works on IAMF stereo too.
- **Rooms that match no standard layout** can hear an object up to about 2 dB louder where two
  rendered channels share a speaker (tested bound; the same happens in any downmix).
- **BS.2051 system G (9.1.4 with screen speakers) is never the target**: its screen pair has no
  fixed angle. Such a room gets the nearest other layout.
- **libiamf's binaural renderer stays out** (B1: C++ with 66 MB of filters). Headphones use the
  engine's spherical-head model (no pinna, so height is not heard) or a mix made for them.
  No head tracking.
- **libiamf 2.0.1 plays a binaural element wrongly**: it has no channel order for that layout, so
  the right channel comes out on the left and nothing on the right. We hand it the descriptors
  with the element declared as stereo, which is how it is coded. The vendored source is
  untouched.
- **Loudness weights changed for 7.1 files of any format**: backs (±135°) count 1.0, as in
  BS.1770-4, instead of 1.41.
- **Stated loudness is trusted** between −70 and 0 LKFS; anything else, a mix of several
  sub-mixes, or DRC measures as before.
- **AAC-LC stays refused** (B1).
- **Outside the card's list**: `render.rs`, `loudness.rs` and `audio_engine/mod.rs`, additions
  only. `lfe_gains()` is untouched for L4; `hrtf.rs` is C11's.

## For B4

- Reference renders can be compared through `FileDecoder` at `set_room(preset)` for any standard
  layout; the limiter is off.
- `docs-site/src/processing/iamf_decoder.md` already covers what plays and how; the card's
  `iamf.md` could be a rename of it plus the conformance results.

## Not tested

Real speakers or headphones; real-world files with moving objects, scalable channel layers or
parameter blocks (libiamf handles them, our tests use fixed positions and gains); Opus and FLAC
beds larger than stereo.

## Licensing

No new dependencies and no new third-party test data.
