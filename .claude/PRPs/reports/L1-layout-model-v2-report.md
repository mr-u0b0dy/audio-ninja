# Report: L1 Layout model v2

- **Plan**: [L1-layout-model-v2.plan.md](../plans/completed/L1-layout-model-v2.plan.md)
- **Branch**: `feat/L1-layout-model-v2`
- **Status**: built and tested in simulation only

## What was built

- `crates/core/src/lib.rs`: `SpeakerDescriptor` v2 (`id`, `name`, `label`, `kind`,
  `azimuth`, `elevation`, `distance`, `max_spl_db`, `latency`) with `position()`,
  `set_position()`, `role()` (derived, for v0.1 clients) and `is_subwoofer()`;
  `SpeakerKind`; `SpeakerLayout.based_on`, `validate()`, `ids()`. `SpeakerRole` stays as
  a compatibility type.
- `crates/core/src/layout.rs` (new): BS.2051 label parsing and printing (`M±nnn`, `U±nnn`,
  `T+000`, `B±nnn`, `LFE1`–`LFE4`) with nominal positions, id rules, validation errors,
  spherical/Cartesian conversion, and the reader that turns v0.1 speakers (`role` +
  Cartesian `position`) into v2.
- `crates/core/src/mapping.rs`: presets as data, same names and v0.1 ids, with labels,
  names, kinds and nominal angles; `PRESET_NAMES`.
- `crates/core/src/router.rs`: `stereo_zone_gains_for` (by label, else position; subwoofers
  out), `ZoneDownmix::from_layout` / `from_gains`. The id rule stays for id-only callers.
- Daemon: `AudioHandle::apply_layout` passes ids and zone gains to the engine (the engine
  keeps `zone_gains`); `POST /layout` takes the v2 shape, the old `preset` and the old
  `speaker_id` shape, refuses invalid layouts with `400` and a message, and answers with
  the layout; `GET /layout` adds derived `role` and `position`; calibration picks
  subwoofers by `kind`; setup file version 3 with migration.
- Docs: API reference, API usage, configuration guide, HTTP stream guide, OpenAPI,
  CHANGELOG, PRD row.

## "Done when" check

| Item | Evidence |
|---|---|
| Custom 13-speaker layout round-trips through API and config | `layout_v2_tests::test_custom_13_speaker_layout_round_trips_through_api_and_config` (POST, GET, file, restart) |
| Routes keyed by speaker id survive a position edit | `layout_v2_tests::test_routes_keyed_by_speaker_id_survive_a_position_edit` (move, rename, relabel; API, file, restart) |
| Migration test loads a v0.1 config | `layout_v2_tests::test_a_v0_1_setup_loads_with_its_routes`, using `tests/fixtures/config-v1-13-speakers.toml`, which was written by the v0.1 code itself (version 1, 13 speakers, two routes) |

## Decisions and deviations

- **Azimuth sign**: the app's existing convention is kept (positive to the right), as the
  old custom-layout request, VBAP, the GUI and the docs already use it. BS.2051 labels keep
  their own sign (`M+030` = front left = azimuth −30). Documented wherever azimuth appears.
- **Preset ids unchanged** (`FL`, `SL`, `RL`, `TFL`, `WL`…), so saved routes and A5's id rule
  keep working. Presets now sit at nominal BS.2051-style angles (7.1 sides at ±90°, rears
  ±135°, tops at 45° elevation) at 1 m, instead of v0.1's rough Cartesian points. L2 owns
  checking preset angles against the spec tables.
- **Migration happens when a speaker is read**, not only in `persist::migrate`, so the
  same conversion covers the setup file and any stored JSON. A v0.1 speaker keeps its exact
  position (converted to spherical), gets the label and name of its role; v0.1 custom
  speakers get no label and their id as name. `based_on` is filled in for v0.1 layouts
  named after a preset.
- **Stereo zones**: folding by label or position instead of by id needed the engine to take
  the gains with the ids (an additive `apply_layout` and one new engine field). A test
  proves the gains are identical to the id rule for every preset speaker.
- **Invalid custom layouts now get `400` with a message**; v0.1 silently dropped speakers
  with a bad distance. A successful `POST /layout` now returns the layout (it returned an
  empty body).
- **Renaming an id** is a new speaker as far as routes go (its routes are dropped); a
  rename that keeps routes can come with the layout editor (J6/L5).
- **Shared ground with D2**: both may add to the setup file. This PR moves
  `CONFIG_VERSION` to 3; if D2 lands first with its own bump, renumber on rebase.

## Validation

- `cargo fmt`, `cargo clippy --workspace --exclude audio-ninja-gui --all-targets
  --all-features -D warnings`, `cargo doc` with `-D warnings`, and the full workspace test
  suite pass locally on Linux; CI covers macOS and Windows.
- No real speakers involved; stereo-zone folding is checked by unit tests only.

## Licensing

No new dependencies.
