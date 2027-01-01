# Examples of the core library

| Example | What it shows |
|---|---|
| `binaural_rendering` | Surround channels mixed down for headphones, with loudness and compression |
| `loudness_processing` | Measuring loudness, bringing it to a target, compression and the limiter |
| `make_ears` | What is in a SOFA file of measured ears, and the file Audio Ninja makes of it |

They print what they do, and work with calculated sound, but for `make_ears`, which needs the name of a file. Run one from the repository root:

```bash
cargo run -p audio-ninja --example loudness_processing
```

[Use the library](../../../docs-site/src/content/docs/sound/library.md) has short programs for placing channels on a
room, headphones, panning and ambisonics.

To add one, put a file in this folder and a line in the table.
