# Report: D11 songs without a gap

- **Plan**: [D11-gapless.plan.md](../plans/completed/D11-gapless.plan.md)
- **Branch**: `feat/D11-gapless`
- **Status**: built and tested on one computer with calculated signals. Nobody has listened to it

## What was built

- **Core**: `decode/trim.rs` cuts off what an AAC encoder adds in MP4 files. `FileDecoder::prepare`, `Resampler::due`,
  `ReferenceRenderer::begin_title`, `Tags::same_album`, `NetStream::remaining`.
- **Engine**: `audio_engine/track.rs`, `AudioEngineHandle::set_next`, and in the snapshot what waits (`next`), what has
  followed (`followed`) and how long the track still plays (`remaining`). None of them is in the API.
- **Queue**: `queue/ahead.rs`. Every call that changes the queue or moves on first catches up with the engine.

## "Done when" check

| Item | Evidence |
|---|---|
| A recording in two pieces is the recording | `follow_tests::test_two_halves_are_the_whole_to_the_last_bit`; with 5.1, bass management, tone and volume, and on headphones: `test_filters_and_speakers_go_on_through_the_change`; resampled: `test_a_resampled_recording_goes_on_too` |
| Other rates and channel counts, IAMF | `test_tracks_of_another_kind_follow_without_silence`, `test_iamf_follows_iamf` |
| Through the queue: files, a web address, an item that is gone | `gapless_tests::a_recording_in_pieces_plays_as_one` |
| Repeat and shuffle | `repeating_has_no_pause_either`, `queue::tests::a_shuffled_round_begins_with_the_item_that_was_opened` |
| Changes shortly before the end | `a_change_shortly_before_the_end_counts`, `a_queue_that_is_cleared_ends_with_the_song` |
| Title, position, seek, stop, pause | `test_what_is_shown_changes_when_it_is_heard`, `test_what_is_heard_is_what_a_command_means`, `test_stop_and_pause_at_the_change` |
| Length of encoded files | `codec_tests::an_album_in_two_files_has_no_gap` (MP3, AAC in MP4, Vorbis, Opus), `decode::trim::tests` |

## Measured

One second of tone cut in two, four times over (8 items, 7 changes), on an output that makes no sound. The pause is the
time it took beyond the length of what was played; the silence is what was sent to the output.

| Format | Pause before | Pause now | Silence inside before | Now |
|---|---|---|---|---|
| WAV, FLAC, ALAC, MP3, Vorbis, Opus | 143 to 145 ms | 0 to 0.6 ms | 0 | 0 |
| AAC in `.m4a` | 110 ms | 0.1 ms | 30 ms | 0 |
| AAC, raw (`.aac`) | 111 ms | 0.7 ms | 30 ms | 30 ms |
| 44.1 and 48 kHz in turn | 162 ms | 0.5 ms | 0 | 0 |

Less than 1 ms is how exactly the clock was read: the samples follow each other directly. With lossy formats, both files
were encoded apart, so the tone is a little off at the cut, as the encoder left it.

## Left with a pause or silence

- Raw AAC, MP3 without a LAME tag, and MP4 from a web address: the length of the added silence isn't known.
- From outputs below 44.1 kHz to a higher rate. Items shorter than about half a second. A web address that takes longer
  than 20 s to answer, or 3 s after another web address (its end is known 5 s ahead, and 2 s are buffered).
- What apps send by DLNA. AirPlay, Spotify and music servers send one stream, and it is as they send it.

## Not tested

Real speakers, real ears, a Raspberry Pi's processor, a slow disc or network drive, files from iTunes itself (the tag was
written by the test), Cast, DLNA and AES67 equipment.
