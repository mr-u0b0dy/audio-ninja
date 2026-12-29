# Report: H6 Developers section

- **Plan**: [H6-developers.plan.md](../plans/completed/H6-developers.plan.md)
- **Branch**: `feat/H6-docs-developers`
- **Status**: built

## What changed for a reader

| Page | Was wrong | Now |
|---|---|---|
| Release process | Two Linux builds, wrong file names, one place for the version, a `Cargo.lock` to commit; a release schedule, a support policy, a hotfix process and announcements that nobody decided on | The five builds and their real files, all five places of the version, and what will probably fail |
| UI spec | No word on what isn't built; an old note that the dark colours still had to be checked | A table of what is missing, compared with the code; the contrast rules that the tests hold |
| App design | - | What is checked, and links to the real pictures of the app |
| Write documentation | Named one generated list | All five, and that CI doesn't run the examples |
| Developers | The way of the sound in the wrong order; "CI is green on Linux, macOS and Windows" for every change | The order of the code; only changes to code are tested on all three |

## Problems found in `release.yml`, for F1

1. **Linux ARM 64-bit can't build**: `pkg-config` refuses to look up ALSA (`alsa-sys`, the daemon) and OpenSSL
   (`openssl-sys`, the command line) for another processor, no ARM version of either is installed, and no linker is set.
   Reproduced here with `cargo check --target aarch64-unknown-linux-gnu`.
2. **One failed build leaves the release without `checksums.txt`** and the separate licence files, and the release is
   already public by then.
3. **macOS installs `gtk4`, `libsoup` and `webkit2gtk`**, which the three programs don't need. If Homebrew doesn't have
   one of them, both macOS builds stop. Not tried.
4. **Run by hand on a branch**, the version becomes `refs/heads/main`.
5. The version is in five files and nothing compares them. `crates/core` doesn't take the workspace's.
6. Programs in the packed files have names such as `audio-ninja-daemon-audio-ninja-linux-x86_64`.

## Not checked

- The workflow itself: it only runs with a tag, and a tag publishes.
- The mockups against the app, picture by picture. The spec's text was compared with the code.
