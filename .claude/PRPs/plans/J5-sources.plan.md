# Plan: J5 Sources view

- **Card**: J5 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J5-sources`
- **Builds on**: J2 (client, store), J3 (shell), J4 (player), D2 (streams, queue), D3 (receivers),
  D7 (library, uploads)

## Goal

Choose what plays and manage the queue, from the desktop app, a browser or a phone.

## Steps

1. **Claim**: J5 row `in-progress` with the branch, first commit.
2. **Without React, tests first** (`src/views/sources/`): the queue as the view shows it, stations kept
   on the device, receivers with the ones this build lacks, inputs, checks before an upload.
3. **Upload** (`src/api/upload.ts`): `XMLHttpRequest`, for its progress; same errors as `ApiClient`.
4. **Sections** (`src/views/sources/`): phones and apps; this computer (capture); internet radio;
   music library; queue. "Open file" in the header.
5. **Files**: a browser or phone sends the file. The desktop app gives a daemon on the same
   computer the path, through the file dialog that is already there.
6. **Component tests** against the mock daemon: loaded, empty, error, unavailable, per section.
7. **Look at it** at three widths and in both themes, and against a real daemon.
8. **Docs**: GUI quick reference, library, streams, receivers and live input guides, READMEs,
   CHANGELOG, PRD row, report.

## Not in scope

Choosing library folders and upload limits (J8), receiver names, ports and policy (J8), capture of
everything the computer plays (D1), AirPlay, Spotify and Snapcast/Sendspin receivers (D4 to D6;
their rows appear when the daemon has them), artwork (I2).
