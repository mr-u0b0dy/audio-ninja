# Plan: B3 IAMF render to the user's own speakers

## Summary
An IAMF file is rendered for the room it plays in: the decoder is asked for the standard layout
nearest to the user's speakers, and what is left of the difference is fitted by position (L3).
The mix, its loudness and headphone playback follow what the stream says.

## User Story
As someone with an unusual set of speakers, I want an IAMF file's beds, objects and ambience
where its maker put them, without converting anything.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: B3
- **Branch**: `feat/B3-iamf-render`
- **Builds on**: B1 (libiamf), B2 (IAMF source), L3 (`PositionMap`)
- **Leaves alone**: `lfe_gains()` (L4), listener mixes (C11), conformance (B4)

## Who renders: libiamf, then `PositionMap`
The card offers two ways. This plan takes libiamf's renderer to the nearest standard layout and
remaps, because:

- libiamf's API hands out one finished mix. Rendering here would mean forking it or rewriting
  the decoder's element reconstruction, demixing, recon gain, mix-gain animation and moving
  object positions.
- It is the reference: B4 can compare against AOM's renders, and authored downmix parameters
  are honoured.
- `vbap.rs` picks wide triangles, is not left/right symmetric and finds none in a flat room;
  `PositionMap` only covers fixed positions. A new free-position panner would do again what
  libiamf does.
- The cost, panning twice, is only paid by rooms that match no standard layout, and choosing
  the nearest one keeps it small.

## Design
- `decode/iamf/target.rs`: choose the `SoundSystem`.
  - Standard rooms get their own layout, so nothing is remapped.
  - Beds in any other room are decoded as they were made and placed by position. They are
    never rendered to something larger, so `spread` keeps working on stereo.
  - Objects and ambisonics get the layout with the least left over: channels that share a
    speaker, speakers nobody plays, channels split between speakers.
- `FileDecoder::set_room(speakers, headphones)`: re-targets at the current position. The
  engine calls it when it places a session, so layout switches and headphones follow.
- Mix presentations: libiamf picks for the room; headphones prefer a mix made for them; a load
  can name one. Labels, layout and loudness are reported.
- Loudness: the mix's integrated loudness for the layout feeds the normalizer, which then
  starts at the right gain. Without it (or with compression on) it measures as before.
- Headphones: virtual speakers and loudness weights go by channel label, heights included, so
  7.1.4 is no longer played from the front centre. A binaural mix is passed through.

## Tests (first)
- Streams are written by a small test-only IAMF writer (LPCM beds, objects, ambisonics).
- An object at each speaker of each standard layout comes out of that speaker.
- 2.0, 5.1 and 7.1.4 rooms: channel mapping of beds; objects pan to the expected speakers.
- Rooms that match nothing; layout switch mid-file keeps position and length; mix choice;
  loudness gain from the first block; headphones left/right.

## Done when (card)
- Tests verify channel mapping for 2.0, 5.1, 7.1.4 layouts and that objects pan to expected
  speakers.
