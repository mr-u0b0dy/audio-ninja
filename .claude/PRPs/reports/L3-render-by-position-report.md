# Report: L3 Render content by position

- **Plan**: [L3-render-by-position.plan.md](../plans/completed/L3-render-by-position.plan.md)
- **Branch**: `feat/L3-render-by-position`
- **Status**: built and tested in simulation only (null outputs; nobody has listened to it)

## What was built

- `crates/core/src/spatial.rs` (new): `PositionMap` (content channels → speakers gain matrix,
  allocation-free `process`, `process_from` to glide), `pan_gains`, `lfe_gains`, `Spread`,
  `labels_for_count` (1–8, 10, 12 and 24 channels), `CONTENT_22_2`, `speakers_for_count`,
  `auto_channels`, `room_labels`.
- `MediaInfo.channel_labels`: BS.2051 labels in channel order, from symphonia's channel mask
  (`decode.rs`), the IAMF decode layout (`decode/iamf.rs`), or the channel count (live inputs).
  Returned by `load-file` and `load-url`.
- `ReferenceRenderer::set_placement`: the map runs after DRC, loudness and binaural, and before
  the limiter, which now works on what each speaker gets.
- Engine: takes the layout's speakers (not only their ids), places every source by position in
  auto and manual mode, for stereo zones and without a layout. A changed map glides over one
  block while playing.
- `processing.spread` (`front` | `fill`): API, setup file, CLI `processing set --spread`.
- `netstream.rs`: a reconnect with another channel layout is fitted by position too.
- Removed: `mapping::downmix_channels`, `mapping::upmix_channels`, `meter::fit_channels`.
- Docs: `spatial/position.md` (new, in the sidebar), API reference, OpenAPI, configuration,
  CLI and IAMF pages, CHANGELOG, PRD row.

## "Done when" check

| Item | Evidence (`crates/core/tests/spatial_tests.rs`) |
|---|---|
| 7.1 → 5.1.2 | `test_7_1_on_5_1_2` |
| 22.2 → 7.1.4 | `test_22_2_on_7_1_4` |
| 5.1 → 2.0 | `test_5_1_on_stereo` |
| 2.0 → 9.1.6 | `test_stereo_on_9_1_6`, `test_stereo_fills_9_1_6_with_the_same_energy` |
| Energy preserved | Σg² = 1 per main channel in all of the above and for every content on every preset; within 0.2 dB on rendered noise (`test_rendered_audio_keeps_its_energy`) |
| Matching positions unchanged | Gain exactly 1 to that speaker, 0 to the others; every preset on itself is the identity |

Also: left/right symmetry for every content on every preset, unlabelled rooms, missing height
layers, LFE rules, labels per file format. Through the engine: a 7.1 file in auto and manual
mode, folding onto a stereo sink, the limiter after the fold, spread (`audio_engine/tests.rs`).

## Decisions and deviations

- **LFE until L4**: `lfe_gains()` is the only place that decides about the LFE. One LFE plays on
  every subwoofer with its energy shared, two go to the subwoofers with their labels, and a room
  without a subwoofer drops it. No +10 dB, no crossover. **L4 replaces that function** (or takes
  the LFE channels, which `Label::is_lfe` marks, out before the map).
- **22.2**: the content layout is `CONTENT_22_2`; the 22.2 room is L2's preset, which merged
  before this phase and has the same labels in the same order (tested). L2 also moved the
  height speakers of 5.1.2 to ±30°, so a height channel now reaches 110° around its layer
  (rear heights play on front heights when there are no others).
- **No HOA for dense layouts** (the card names it): content channels are fixed points, and in a
  dense layout the nearest speaker or pair is already close. An HOA decode would spread every
  channel over many speakers. HOA remains for scene-based content (B3).
- **Layered pairwise VBAP** instead of the 3D triplets in `vbap.rs`: `Vbap3D` takes the first
  triangle that contains the source, which can be a very wide one, is not left/right
  symmetric, and finds none in a flat room. Channels carry their layer in their label, so they
  are panned inside it.
- **Energy instead of BS.775 levels**: as the card asks, so surrounds on a stereo pair are no
  longer 3 dB down, and mono on a stereo pair is 3 dB lower per speaker than before. Stereo
  zones keep their own BS.775-style fold of the layout (A5), so a zone still has surrounds 3 dB
  down. One exception: a room with a single speaker takes everything but the centre at −3 dB.
- **Auto routing** puts each layout speaker on the device channel of its position when the device
  has the usual 1–8 channels, so a 7.1 device keeps backs and sides apart; the test tone and
  meters follow. Layouts with other speakers go in order, as before.
- **Layout switches (L5)** now notice a moved speaker: the switch used to be skipped when ids,
  zone gains and routes were the same. A rename alone still changes nothing in the sound.
- **Older core API**: `MediaInfo` has a new public field and three functions are gone. Nothing
  in the workspace used them outside this change.
- **Setup file**: `spread` is an additive field with a default. No version bump;
  `test_version_1_file_loads_as_current` loads a file without it.

## For B3

`PositionMap::new(labels, room, spread)` places any bed; `pan_gains(label, room)` one channel.
Objects with a free, moving position are not covered: they need a panner that takes an azimuth
and elevation. Binaural and the loudness weights still go by channel count
(`hrtf::virtual_speakers`), so 7.1.4 on headphones plays from the front centre.

## Licensing

No new dependencies.
