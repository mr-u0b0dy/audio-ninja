# Plan: J3 app shell

- **Card**: J3 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J3-app-shell`
- **Builds on**: J1 (tokens, themes), J2 (API client, store, mock daemon)

## Goal

The frame every screen sits in: navigation at three widths, the mini player, the theme switch,
the daemon's status and picker, and the pairing screen. J4 to J8 then fill in one screen each,
in parallel, without editing the same files.

## Steps

1. **Claim**: J3 row `in-progress` with the branch, first commit of the PR.
2. **Router** (`src/shell/router.ts`): the address after `#`, such as `#/room/edit`. It works the
   same in Tauri, in the web UI the daemon will serve (J9) and on Android, with no server rules.
   Forty lines, so no dependency.
3. **Width** (`src/shell/useLayout.ts`): `phone` (under 600), `tablet` (600 to 1023), `desktop`
   (1024 and up) from `matchMedia`. The navigation differs in structure, not only in style, so it is
   picked in code; screen readers then never meet a hidden second copy.
4. **Shell** (`src/shell/`): rail, collapsed rail with labels on hover and focus, bottom tabs, skip
   link, connection banner, mini player, page title, polite announcements.
5. **Player parts** (`src/player/`): what is playing in words, play and pause, progress, volume.
   J4 uses the same parts on Now playing.
6. **Daemons** (`src/daemons/`): the list of known daemons kept on the device, the picker in
   Settings, the pairing screen. An address and code are tried before the app switches to them.
7. **Shared components** (`src/components/`): view frame, empty state, error banner, icons.
8. **One file per screen** (`src/views/`): J4 to J8 each own theirs. Until then each says it isn't
   ready; Now playing has the basic controls, because the mini player is hidden there.
9. **Tauri**: the security policy allows other daemons; the window can be made phone-narrow.
10. **Tests first**: router, now-playing words, daemon list; the shell at 375, 800 and 1280 px; a
    keyboard walk; pairing; the security policy pinned.
11. **Look at it**: the desktop app under Xvfb at the three widths and both themes, and paired
    with a daemon on a non-loopback address.
12. **Docs**: GUI quick reference, configuration, `crates/gui/README.md`, CHANGELOG, PRD row, report.

## Not in scope

Room plan and up next (J4), finding daemons on the network and QR codes (K2), the rest of
Settings and first run (J8).
