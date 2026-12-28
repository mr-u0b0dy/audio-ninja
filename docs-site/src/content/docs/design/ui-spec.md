---
title: "UI spec v0.2: Daylight plan"
---

This is the design of the Audio Ninja app (direction A, approved December 24, 2026), on the desktop, in
the browser and on Android. The [roadmap](../todo/index.md) says what is built.

**Mockups:** static HTML copies of every approved screen are in
`docs-site/public/design/mockups/` (on the docs site:
[/design/mockups/](../../../../public/design/mockups/index.html)). They are references for layout, copy and
states. They use inline styles: do not copy that markup into the product. Build from the tokens
and rules on this page.

## Idea

The app is a floor plan of your room, drawn like an architect's plan on daylight paper. The
room plan is the one bold element: speakers are marks on it, sound lights them up, height
speakers sit on a second ring, stereo zones are dashed. Everything around it stays quiet:
plain lists, plain controls, no cards with shadows.

## Principles

1. **Listening first.** The home view is Now playing: what's on, where it's coming from, the
   room lit up by it. Setup lives in Room, Sound and Calibrate, reached when needed.
2. **Colour means state, not decoration.** Cobalt is live sound and the main action; teal is
   height; amber is LFE/subs; violet dashed is a stereo zone; red is a problem. Nothing else is
   coloured.
3. **Honest numbers.** Never show a measurement that wasn't measured. Missing data shows `—`
   with a reason. Simulated data carries "Simulated preview". No battery icon where the device
   doesn't report one.
4. **Say it plainly.** Sentence case, everyday words ("2.1 s behind", "Charge soon"), errors that
   say what happened and what to do. No ALL-CAPS labels, no jargon in the main path; technical
   detail (dBFS, ms, codec) goes in Health and expandable rows.
5. **One codebase, every view everywhere.** Desktop app, daemon-served web UI and the Android app
   share the same React components. No view is desktop-only.
6. **Motion answers actions.** Speakers glow with real level; view changes are instant; no
   entrance animations. `prefers-reduced-motion` turns level glow into a static state.

## Tokens

Define these as CSS custom properties in one tokens file; components never use raw hex.

| Token | Light | Dark | Use |
|---|---|---|---|
| `--ground` | `#EDF0EA` | `#141917` | Page background, room plan paper |
| `--panel` | `#F4F6F1` | `#1C2220` | Side panels, list rows, inputs |
| `--line` | `#C9CFC6` | `#333C38` | Borders, plan walls, dividers |
| `--ink` | `#18201D` | `#E6ECE7` | Text, speaker marks at rest |
| `--muted` | `#56605B` | `#9AA59F` | Secondary text |
| `--live` | `#2A44E8` | `#7D8CFF` | Live sound, main buttons, focus ring |
| `--height` | `#0F7A66` | `#4CC2A6` | Height speakers and ring |
| `--lfe` | `#A4621A` | `#D9954A` | Subwoofers, LFE |
| `--zone` | `#7A4FB0` | `#B28AE0` | Stereo zones (always with a dashed border) |
| `--ok` | `#1F7A50` | `#5CC98F` | In sync, battery fine |
| `--warn-bg` | `#FBF0DC` | `#3A2E17` | Rows that need attention |
| `--error` | `#B3261E` | `#FF8A80` | Problems, battery at 20 % or less |

The dark values of `--ok`, `--warn-bg` and `--error` were not drawn on the canvas; check their
contrast when building. All text/background pairs must reach WCAG AA (4.5:1 body, 3:1 large text
and UI marks); check both themes in CI.

**Theme:** follows the system by default; Settings offers Light, Dark, System. Now playing also
works dark at night (mockup `now-playing-dark.html`).

**Type:** Schibsted Grotesk (SIL OFL), bundled with the app, never loaded from Google Fonts at
runtime (the mockups do; the product must not). Weights 400, 600, 800. Scale: 13 / 15 / 17 / 20 /
28 / 40 px; body 15 px desktop, 16 px phone. Tabular numbers for times, levels and percentages.

**Space and shape:** 4 px base (4, 8, 12, 16, 24, 32, 48). Radius 4 px for rows and inputs, 8 px
for nav items and buttons, round for speaker marks. No shadows. Borders are 1 px `--line`; stereo
zones use 1.5 px dashed `--zone`.

## Navigation

| | Desktop and wide web (1024 px and up) | Tablet / narrow web (600–1023 px) | Phone (under 600 px, Android) |
|---|---|---|---|
| Nav | Left rail, 216 px: Now playing, Sources, Room, Sound, Calibrate, Health; Settings at the bottom; daemon name with a status dot | Collapsed rail with icons, labels on hover and focus | Bottom tabs: Now playing, Sources, Room, More (More holds Sound, Calibrate, Health, Settings) |
| Mini player | Bottom bar across the content when not on Now playing | Same | Above the tabs |
| Daemon picker | Settings → Daemons; the status dot opens it | Same | Top of More and on the connect screen |

Every view works at every width: wide layouts become a single column, and tables become lists
with the same information.

## Views

Each view lists what it must contain and the states it must handle, with its mockup.

- **Now playing** (`now-playing.html`, `now-playing-dark.html`, `android-now-playing.html`):
  title, source, transport, volume; the room plan with speakers glowing by real level, height
  ring, subs, zones; format line (for example "IAMF 7.1.4 → your 5.1.2") and render mode;
  "I'm sitting here" (L9); battery badge on a speaker at 20 % or less (C12). Empty state:
  "Nothing playing" with a button to Sources.
  The cover, when the daemon has one, is a square with 4 px corners: 176 px above the title, 96 px
  beside it on the phone, 44 px in the mini player. The artist is under the title. Without a cover
  nothing stands in for it, and the title takes the room. Without a title, the name of the file,
  station or sender is the title. The title is never left empty.
- **Sources** (`sources.html`): files and library (D7: upload from this device, browse the
  daemon's folders), radio, streams and queue (D2), system capture (D1), receivers (D3–D6:
  UPnP, AirPlay, Spotify, Snapcast/Sendspin), each with its status. Unavailable items say why
  ("Spotify isn't in this build").
- **Room** (`room.html`, `room-edit-layout.html`, `android-room.html`): the plan; a table of
  speakers (label, name, output it's wired to, delay, level, battery where reported); stereo
  zones with on/off and "x s behind"; layout editor: start from a preset (L2), drag speakers,
  name them, BS.2051 labels, import/export JSON, save (L5); auto-place (L8); bass management
  (L4); the Bluetooth-as-one-speaker warning (C3); headphone listeners listed separately from
  room speakers (C11, K4).
- **Sound** (`sound.html`): loudness, dynamic range and Night mode, dialogue lift, headphones
  (binaural, HRTF choice I1), noise compensation with a live room-noise readout (N1),
  experimental anti-noise behind its switch with its limits shown (N4).
- **Calibrate** (`calibrate.html`): mic choice (USB mic, phone L7), step by step per speaker,
  live mic meter with noise floor (N3), results with distance, level and delay and a
  before/after response; the "Too noisy" stop message.
- **Health** (`health.html`): one summary line ("Two speakers need attention…"), then a row per
  output: speakers, latency, drift, dropouts, status, battery; CPU per feature (N2); rows that
  need attention use `--warn-bg`.
- **Settings** (`settings.html`): daemons and pairing (QR and code, A3/K2), theme, outputs and
  inputs, receivers on/off, Home Assistant (E1), updates, licences (A6), about.
- **First run** (`first-run.html`): find or enter a daemon, pair, choose a layout preset, then
  calibrate or skip. Android connect screen: `android-connect.html`.

Features that came after the canvas (auto-place, follow the listener, noise, anti-noise,
headphone listeners) have no mockup: follow the rules above and the existing screens' patterns.

## Shared components

Build once, use everywhere: room plan (SVG, keyboard-navigable speakers, each with an
accessible name like "Rear left, playing, battery 72 percent"), speaker row, zone row (dashed),
battery glyph (hidden when unknown; ok; low at 20 % or less in `--error`; critical at 5 % or
less; charging with a bolt), level meter, status dot, mini player, transport, slider with a
numeric input, empty state, error banner, "Experimental" tag, warning dialog (used by C3 and N4).

## Accessibility

The keyboard reaches everything in visual order; a visible 2 px `--live` focus ring; every
control has a label; colour is never the only signal (battery shows a percent, zones are dashed,
status has words); touch targets at least 44 px on phone; live updates announced politely (now
playing changes, "Patio battery low"), never on every level change.
