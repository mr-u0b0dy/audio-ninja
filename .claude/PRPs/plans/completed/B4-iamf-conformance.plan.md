# Plan: B4 IAMF conformance + docs

## Summary
Play AOM's own IAMF test streams, compare with AOM's reference renders, fix what is ours and
small, and say in the docs what was and wasn't compared.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: B4
- **Branch**: `feat/B4-iamf-conformance`
- **Builds on**: B1 (libiamf), B2 (IAMF source), B3 (render for the room)

## Choices
- **All vectors, not a selection**: `tests/` of libiamf at the vendored commit has 333 streams
  (5 GB with MP4 versions and references). They are BSD-3-Clause-Clear but too big to commit, so
  a script fetches them and a test compares them when `IAMF_VECTORS` is set.
- **Own workflow**: on PRs that change the IAMF code, and by hand. The per-PR checks keep their
  length; only a 7.6 KB stream is added to them.
- **Two paths**: libiamf by itself, so that a mismatch can be placed, and `FileDecoder` in a room
  with the reference's layout, because that is what plays.
- **Rule**: AOM's (`run_decode_and_psnr_test.py`), without its hole: one exact channel makes the
  mean PSNR infinite.
- **Expected figures are asserted**, so an incomplete download or a skipped group shows.

## Done when (card)
- The conformance job is green; the docs are published.
