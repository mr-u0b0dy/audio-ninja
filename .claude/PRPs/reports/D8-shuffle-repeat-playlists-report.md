# Report: D8 shuffle, repeat and saved playlists

- **Plan**: [D8-shuffle-repeat-playlists.plan.md](../plans/completed/D8-shuffle-repeat-playlists.plan.md)
- **Branch**: `feat/D8-shuffle-repeat-playlists`
- **Status**: built and tested on one computer with simulated sound

## What was built

- **Daemon**: shuffle and repeat in `queue.rs`, with `POST /queue/mode`. Playlists in `saved_playlists.rs`, with the calls
  under `/playlists` and the event topic `playlists`. Uploads that are in a playlist are neither cleaned up nor deleted.
- **Setup file**: `repeat`, `shuffle` and `unshuffled` under `[queue]`, all optional, so still version 3. Each playlist is
  a file in `playlists/` beside it.
- **Home Assistant**: a switch for shuffle, a select for repeat, and both as attributes of **Playback**.
- **Command line**: `audio-ninja queue list|play|next|previous|shuffle|repeat|clear` and
  `audio-ninja playlist list|show|save|play|queue|add|remove|rename|delete`.
- **The app**: two buttons in Now playing and on the queue, **Save** on the queue, a **Playlists** section in Sources, and a
  choice of what **+** in the music library adds to. The rows of the queue, which can be dragged, became `Items.tsx`, which
  a playlist uses too.
- **Android**: "next" on the lock screen also works at the end of a queue that repeats.

## Decisions

- **The items are always in the order they play.** Shuffle moves them and remembers the old order, instead of a hidden play
  order next to the list. Every client that shows what comes next stays right.
- **Shuffle leaves what has played alone.** Turning it off gives back the old order of the whole queue, so what was played
  early in the mix can come again. Other players do the same.
- **A queue that has ended is mixed whole** when shuffle is turned on, because nothing is left after its last item.
- **Several tracks added to a shuffled queue** are mixed among themselves, and go where they were put.
- **With repeat and shuffle**, each round has a new mix, which never begins with the item that has just played.
- **Next leaves an item that repeats.** At the end of the queue, next starts over only if the whole queue repeats.
- **A playlist plays in place of the queue.** If none of its tracks can be loaded, the old queue comes back.
- **Saving takes the whole queue**, in its order from before the mix. A name that is taken needs `replace`.
- **A repeated item isn't written to the setup file each time**: nothing in it has changed.

## "Done when" check

| Item | Evidence |
|---|---|
| Shuffle, and the order back | `queue::tests::shuffle_mixes_what_is_to_come_and_gives_the_order_back`, `a_shuffled_queue_can_be_changed_and_still_finds_its_order` |
| Repeat one and all, past files that are gone | `netstream_queue_tests::queue_repeats_one_item_or_all_of_them`, `a_repeating_queue_of_missing_files_gives_up` |
| Save, change, play and restart with a playlist | `netstream_queue_tests::a_playlist_is_saved_changed_and_played`, `e2e_queue_and_playlists` (command line), `e2e/playlists.spec.ts` (the app in Chromium on a real daemon) |
| Older setup files load | `queue_survives_a_restart_and_old_files_load_without_one`, `queue::tests::config_round_trip` |

## Left out

- Playing without a gap, also between the rounds of one item: it is loaded anew each time.
- Shuffle and repeat buttons on Android's lock screen, and both in the terminal screens (`audio-ninja tui`), which don't
  show the queue.
- The DLNA receiver keeps saying that it plays in normal order: the app that sends has its own queue.
- Files of other players (`.m3u`, `.pls`).
- Radio stations can get into a playlist from the queue, the command line or the API, but have no **+** in the app.

## Not tested

Real speakers, a real phone, and the Universal media player of a real Home Assistant with the new lines.

## New dependency

`fastrand` 2 (Apache-2.0 or MIT), for the order of the mix. It was in the tree already, for the tests.
