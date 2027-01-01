# The ears that are included

`kemar.ears` is what Headphones mode uses unless told otherwise: a KEMAR dummy head with its normal ears, from 710
directions, measured by Bill Gardner and Keith Martin at the MIT Media Laboratory in 1994.

- **Terms**, from <https://sound.media.mit.edu/resources/KEMAR.html>: "This data is Copyright 1994 by the MIT Media
  Laboratory. It is provided free with no restrictions on use, provided the authors are cited when the data is used in
  any research or commercial application." They are cited in `NOTICE` and in the docs.
- **Source**: the SOFA version of it, `MIT_KEMAR_normal_pinna.sofa`, as in
  [libmysofa](https://github.com/hoene/libmysofa) at commit `648eed0` (`share/`), SHA-256
  `2768ac841213a7ae11d1ea7fd0f25a69b39216102dc5dd913ea6ba0f0dc57e28`.
- **Changed**: not the responses themselves but what Audio Ninja needs of them, which is the level of each frequency and
  the delay between the ears. `crates/core/src/hrtf/ears.rs` says how.

To make it again:

```bash
cargo run --release -p audio-ninja --example make_ears -- MIT_KEMAR_normal_pinna.sofa \
  crates/core/src/hrtf/ears/kemar.ears "KEMAR dummy head (MIT, 1994)" \
  "Copyright 1994 by the MIT Media Laboratory. Free with no restrictions on use, provided the authors are cited."
```
