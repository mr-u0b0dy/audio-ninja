# Examples of the core library

| Example | What it shows |
|---|---|
| `binaural_rendering` | Surround channels mixed down for headphones, with loudness and compression |
| `hrtf_binaural` | The library's older table of head responses, which the player doesn't use |
| `loudness_processing` | Measuring loudness, bringing it to a target, compression and the limiter |

They work with calculated sound and print what they do. Run one from the repository root:

```bash
cargo run -p audio-ninja --example loudness_processing
```

[Use the library](../../../docs-site/src/content/docs/sound/library.md) has short programs for placing channels on a
room, headphones, panning and ambisonics.

To add one, put a file in this folder and a line in the table.
