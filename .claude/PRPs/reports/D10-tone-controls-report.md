# Report: D10 bass, treble and an equalizer

- **Plan**: [D10-tone-controls.plan.md](../plans/completed/D10-tone-controls.plan.md)
- **Branch**: `feat/D10-tone-controls`
- **Status**: built and tested on one computer with calculated signals. Nobody has listened to it

## What was built

- **Core**: `tone.rs` (settings and filters), low and high shelves in `dsp.rs`, an allowance for the limiter, both used by
  `ReferenceRenderer`.
- **Daemon**: `tone` in the processing settings: `enabled`, `bass_db`, `treble_db`, `equalizer_db` (ten gains), each from
  −12 to 12 dB. It is saved, and sent with the `config` event.
- **Command line**: `audio-ninja tone show|set|on|off|flat`, and a line in `processing show`.
- **The app**: **Tone** in the Sound view, with bass, treble, a fold-out equalizer, a switch and **Set all to 0**. The chain
  of steps has six steps now, in two rows on wide screens. A daemon without the setting shows none of it.

## Decisions

- See the plan for the place in the order and the clipping.
- **Moving a slider turns the tone on.** Who moves one wants to hear it.
- **Gains, not free bands, in the API.** Calibration has free bands for each speaker (`routes[].peq`).
- **Reset to defaults** in the Sound view sets the tone flat as well.

## "Done when" check

| Item | Evidence |
|---|---|
| The curves against the settings | `tone::tests::test_the_equalizer_does_what_its_sliders_say` (44.1, 48 and 96 kHz), `test_bass_and_treble_turn_up_their_end`, `dsp::tests::test_shelves_lift_their_side_only` |
| A routed speaker, the subwoofer and a zone; routes stay | `audio_engine::tests::test_the_tone_is_on_every_output_and_leaves_the_correction` |
| Flat is bit for bit the sound | `tone::tests::test_flat_and_off_leave_every_sample_alone`, and the end of `test_a_change_glides` |
| No limiting while the volume leaves room; never above the ceiling | `render::tests::test_a_boost_is_limited_only_where_the_speakers_would_be`, `audio_engine::tests::test_a_boost_uses_the_room_that_the_volume_leaves` |
| The loudness stays | `render::tests::test_the_tone_does_not_move_the_loudness` |
| Older setup files, saving | `processing::tests::test_tone_is_flat_unless_set`, `persistence_tests` |
| API, command line, app | `api_tests::test_tone_controls`, `e2e_daemon_cli`, `Sound.test.tsx`, `e2e/tone.spec.ts` (the app in Chromium on a real daemon) |

## Measured by calculation

- Sine tones through the filters at 48 kHz: bass at +6 dB gives 6.0 dB at 30 Hz, 3.0 at 150 Hz, 0.4 at 300 Hz and 0.0 from
  1 kHz on. Treble at +6 dB gives 0.7 dB at 3 kHz, 3.0 at 5 kHz and 6.0 at 15 kHz.
- 60 random curves: at most 0.01 dB off at any slider's frequency.
- All twelve filters on, in an optimised build on a cloud computer: 0.6 % of one processor core for 2 channels, 2.1 % for 8,
  4.5 % for 16. Flat costs next to nothing. A change takes 0.2 ms to work out.

## Left out

- Presets by name ("Rock", "Speech"), a tone for each speaker, zone or phone, a drawing of the curve.
- Home Assistant and the terminal screens (`audio-ninja tui`).

## Not tested

Real speakers, real ears, a Raspberry Pi's processor, a real phone.
