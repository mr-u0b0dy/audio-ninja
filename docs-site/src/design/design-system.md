# Audio Ninja GUI - Design System

> This describes the current GUI. The approved redesign is in [UI spec v0.2](ui-spec.md); this page is replaced when track J of the roadmap lands.

The desktop GUI looks like a piece of studio hardware: a bronze-black console with
flat panels, and one bold element, the meter bridge. This page covers its colours,
type, layout and behaviour.

**Source of truth:** `crates/gui/public/tokens.css`. The canvases read the same
tokens at runtime (`readTheme()` in `app.js`), so change a value there and every
surface follows.

## Principles

1. **Orange means live.** Signal orange marks things that are playing or armed:
   the active view, the play button while playing, a speaker that is sounding, the
   active test tone. When nothing is playing the screen is almost free of orange.
2. **The meter bridge is the one bold element.** Everything else stays quiet: no
   hover glow, lift, ripple, shadow or gradient on panels and buttons.
3. **Never show invented numbers as measurements.** Simulated data carries a
   "Simulated preview" badge. Missing data shows `—` with a reason, never a guess.
4. **Motion only answers state.** Meter ballistics, LEDs and view switches are
   instant. There are no entrance animations. With `prefers-reduced-motion`,
   meters skip release smoothing.

## Colour tokens

| Token | Value | Use |
|---|---|---|
| `--bed` | `#161311` | Window background, canvases, meter tracks |
| `--plate` | `#201B18` | Panels |
| `--plate-raised` | `#2B2521` | Controls, the meter bridge |
| `--seam` | `#3A322C` | Borders, grid lines, idle LEDs |
| `--ink` | `#EDE6DE` | Text, ear-level speakers |
| `--ink-muted` | `#A39A90` | Labels, help text |
| `--signal` | `#E8590C` | Live state, primary actions |
| `--ember` | `#FFB15C` | Focus ring, meter peak ticks |
| `--meter-safe` | `#9BBF4A` | Meter below −18 dBFS, "on" LEDs |
| `--meter-hot` | `#F2B33D` | Meter −18 to −6 dBFS, warnings |
| `--meter-clip` | `#E5484D` | Meter above −6 dBFS, clip LED, errors |
| `--tone-height` | `#7FA7C9` | Height speakers |
| `--tone-lfe` | `#C98A4B` | LFE |

Radii: `--r-control` 3px (inputs, buttons), `--r-module` 6px (panels). Spacing:
4 / 8 / 12 / 16 / 24 / 32px (`--s-1` to `--s-8`).

## Typography

One family: **Archivo** (variable weight and width), bundled in
`crates/gui/public/fonts/` under the SIL Open Font License (`OFL.txt`). The GUI's
content security policy blocks remote fonts, so it must stay local.

| Role | Size | Weight | Width |
|---|---|---|---|
| Meter ticks | 11px | 400 | 75% |
| Labels | 12px | 500 | 80% |
| Body | 14px | 400 | 100% |
| Panel titles | 16px | 600 | 100% |
| View titles | 20px | 700 | 112% |
| Readouts | 28px | 600 | 87.5%, tabular numbers |

Labels use sentence case; there are no all-caps labels and no monospace. Numbers
use tabular figures so readouts don't jitter.

## Layout

```
┌ title bar: logo, sample rate, uptime, connection ──────────────────┐
├ rail ────┬ workspace (scrolls) ────────────────────────────────────┤
│ Monitor  │ view title                                              │
│ Sources  │ panels on a 12-column grid, sized by content            │
│ Process. │                                                         │
│ Speakers │                                                         │
│ Calibr.  │                                                         │
├──────────┴─────────────────────────────────────────────────────────┤
│ transport │ file, state │ seek │ In L/R, Out L/R meters │ clip LED │
└────────────────────────────────────────────────────────────────────┘
```

- Everything is left-aligned; numbers are right-aligned in tables.
- Panels sit on a 12-column grid with 16px gaps. Sizes follow content, so this is
  not a uniform card grid.
- Below 900px the rail becomes a strip under the title bar, and the bridge
  stacks into transport, seek and meter rows. Below 640px the processing chain
  goes to one column.
- The processing chain is the only numbered element, because it is a real
  sequence: compression → loudness → binaural → headroom → volume, the engine's order.

## Meter scale

- Linear in dB from −60 to 0 dBFS; anything at or below −60 reads `—`.
- Colour zones: safe below −18 dBFS (70% of the width), hot from −18 to −6 (to
  90%), clip above −6.
- Peak hold 1.5 s, release 20 dB/s, fed at 10 Hz while audio or a test tone is
  playing. The bridge dims when the daemon is offline, and the meters stay still.
- The clip LED latches when the engine reports clipping; click it to reset.
- Per-speaker meters (Monitor and the Speakers wiring table) use the same
  ballistics.

## Logo

- Geometric audio waveform fused with a ninja silhouette
  (`crates/gui/public/audio-ninja-logo.png`, icons in `crates/gui/icons/`).
- The icons in `crates/gui/icons/` are placeholders made from the logo. Replace them
  with `make icons SOURCE=path/to/icon.png`; see `crates/gui/README.md`.
- Title bar: 24×24, left of the name. Window and bundle icons: from 32×32 up.
- Keep at least 8px of clear space around it; it reads on `--bed` and `--plate`.

## Accessibility

- Every control has a visible 2px `--ember` focus ring.
- The rail is a tablist with roving tab index: arrow keys, Home and End move
  between views.
- Status is never colour alone: LEDs always sit next to text, and meters print
  their dB value.
- Text contrast: `--ink` on `--plate` is about 13:1 and `--ink-muted` on `--plate`
  about 6:1, both above WCAG AA.
