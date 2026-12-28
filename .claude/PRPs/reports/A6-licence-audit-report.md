# Report: A6 Licence and proprietary-code audit

- **Plan**: [A6-licence-audit.plan.md](../plans/completed/A6-licence-audit.plan.md)
- **Branch**: `feat/A6-licence-audit`
- **Status**: done, except the origin of two images, which only the maintainer knows

## Done when

| Item | Result |
|---|---|
| `cargo deny check licenses bans sources` passes in CI | Yes, in the new job Licences, needed by `CI passed` and run nightly |
| Names of proprietary formats only in non-goals and legal text | Yes, apart from the roadmap itself, earlier reports, the changelog, the rule in `CONTRIBUTING.md` and the deprecated `atmos_7_1_4()` |
| Every module's provenance, every asset's licence | Below, and in [assets/README.md](../../../assets/README.md) |

## What it found

- **Uncredited code**: the K-weighting filter in `loudness.rs` has libebur128's formulas and its six constants to
  the last digit. It is MIT, so it may stay; its notice was missing. Added to `NOTICE`, the module and the
  licence list.
- **Release archives had no licences**: only programs. They now have `LICENSE`, `NOTICE` and
  `THIRD-PARTY-LICENSES.txt` (crates, vendored C code, npm packages, font). The release workflow hasn't run with it yet.
- **`NOTICE` was missing** the font, one folder of test vectors and the EBU's loudspeaker table.
- **Plans for proprietary formats** in `.github/copilot-instructions.md` and `crates/daemon/README.md`, together with
  FFmpeg bindings. Removed. The "Atmos" workflow in the docs used commands that don't exist; it is
  now an IAMF one with real commands.
- **"Auro-3D style"** in the names of four presets. They are now "9.1 with heights" and so on; ids unchanged.
- **Ten Rust files** without the SPDX header. Added.

## Dependencies

- **Crates** (all systems, all features, the desktop app and test tools): MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib,
  Unicode-3.0, or a choice that includes one of them. MPL-2.0, used unchanged: symphonia and a few crates under
  Tauri. `target-lexicon` (Apache-2.0 with LLVM exception) only runs during a build. All from crates.io.
- **`crates/core/fuzz`** is a workspace of its own that CI doesn't check. `libfuzzer-sys` adds the NCSA licence; it is a
  test tool and never ships.
- **npm, the app**: 284 packages. React, React DOM and scheduler ship (MIT); the rest are tools.
- **npm, the docs site**: VuePress and its theme, checked by hand once: MIT, ISC, BSD, Apache-2.0, 0BSD, Unlicense,
  BlueOak, Python-2.0, CC-BY-4.0. No lock file and no check in CI: H4 replaces it.
- **From the system on Linux**, linked dynamically and not shipped: ALSA's library, and GTK and WebKitGTK for the desktop app (LGPL).
- **AAC** comes from symphonia (MPL-2.0). `deny.toml` bans the FDK AAC and FFmpeg bindings by name, because the
  bindings' own licences would pass.

## Where the code comes from

How it was checked: module docs, the history, copyright notices and "ported from" remarks, long constants and
tables, and signs of keys. That finds what leaves traces. It can't prove that nothing else was copied.

| Code | Source |
|---|---|
| `crates/iamf-sys/vendor` | libiamf, oar, Opus, libFLAC at the pinned commits. A fresh `vendor.sh` run gives the same files, byte for byte |
| `crates/iamf`, `decode/iamf*` | Wrapper of libiamf; IAMF v1.1.0; ISO/IEC 14496-12 |
| `decode`, `codecs`, `tags`, `artwork`, `netstream` | symphonia; public descriptions of ICY |
| `opus` | `opus-pure`; RFC 7845, RFC 6716 |
| `flac` | RFC 9639 |
| `loudness` | ITU-R BS.1770; the K-weighting filter is libebur128's (MIT) |
| `vbap`, `mapping`, `spatial` | Pulkki's published method; positions from ITU-R BS.2051 |
| `hoa` | Textbook formulas, simplified |
| `hrtf` | Brown and Duda's published spherical-head model; no measured data |
| `dsp`, `bass` | RBJ Audio EQ Cookbook (formulas) |
| `dspconfig` | File formats of CamillaDSP and BruteFIR, from their documentation |
| `resample`, `calibration`, `measure`, `clock`, `live`, `input`, `output`, `render`, `router`, `latency`, `meter` | Standard methods; no other source named or found |
| `ptp`, `timesync` | Public descriptions of IEEE 1588 messages; our own protocol |
| `sink/aes67` | RFCs 3550, 3190, 4566, 7273, 2974; not the AES67 text |
| `sink/cast` | Google's public Cast documentation, the published `cast_channel.proto` |
| `sink/dlna`, `receiver/dlna` | UPnP Device Architecture 1.1 and AV specifications |
| `sink/snapcast`, `receiver/snapcast` | Snapcast's protocol document |
| `sink/sendspin`, `receiver/sendspin` | The Sendspin specification (Community Specification License 1.0) |
| `receiver/raop` | Unofficial AirPlay descriptions, RFCs 2326, 4566, 3550. No Apple key or code |
| `sink/rtp`, `speaker`, `speaker_proto`, `listener` | Our own protocol over RTP (RFC 3550) |
| Daemon MQTT | `rumqttc`; Home Assistant's MQTT discovery documentation |
| Daemon (rest), CLI, speaker, the app | Written for this project |
| `presets/layouts.toml` | ITU-R BS.2051 positions; which speakers from IAMF, BS.2051 and public descriptions |

## For the maintainer

1. **Logo and banner**: neither the history nor the files say who or what made them. Say how each was made, and with
   which tool or stock art if any, before packages or a store listing use them. The app icons are made from the logo.
2. **GitHub topics**: remove `atmos` and `dolby-atmos` from the repository.

## Not settled

- **Patents** weren't looked into. AAC-LC decoding ships in the programs; whether that needs a licence
  somewhere is a question for a lawyer.
- **"Not certified"** on the legal page is from the absence of any sign of it.

## New dependencies

None. CI and `make licences` use cargo-deny and cargo-about (both MIT or Apache-2.0).
