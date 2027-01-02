# Plan: D11 songs without a gap

- **Card**: D11 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/D11-gapless`

## Design

- **The queue opens, the engine joins.** The queue's watcher opens the next item off the engine's thread, 20 s before the
  end, and hands it over (`set_next`). When the decoder reaches the end, the engine reads on from the next one. The
  outputs, their timeline, the renderer, bass management and the resampler never notice.
  - Loading quicker would not do: stopping and starting the outputs takes 50 ms by itself, and more on network speakers.
  - Two players with a crossfade would change what was recorded.
- **Within one block.** If both have the same rate and channels, the last block of one is filled up with the first frames of
  the other. So every stage works on the same blocks as for a file in one piece, and the result is the same to the bit.
- **Decoded and heard are two things.** For the tenth of a second in which the old song still plays, `Session.before` keeps
  it: title, position and seek mean that one, and `load_seq` counts up when the next one is heard.
- **Sample rate**: the outputs keep theirs. Only when they run below 44.1 kHz and the next song is higher do they start
  again, with a pause.
- **Loudness**: the gain glides from where it is. Songs of the same album share one measurement.
- **The queue stays the authority.** It looks again after each change, and takes back what it handed over. If a change comes
  after the next song was decoded, that one is stopped and the right one is loaded.
- **Silence from encoders**: symphonia trims MP3, Vorbis and Opus, but not AAC in MP4. `decode/trim.rs` reads the edit list
  and `iTunSMPB`.

## Steps

1. Core: trim MP4, decode ahead, what the resampler holds back, the renderer across titles.
2. Engine: `track.rs` (source, tags, position), `set_next`, the change, what is shown.
3. Queue: what comes next, opening it ahead, catching up with the engine.
4. Tests against the recording in one piece; measure before and after.
5. Docs, changelog, roadmap, report.
