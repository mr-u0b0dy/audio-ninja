/**
 * How each colour token is used, so the contrast test checks every pair by its
 * use (ui-spec.md, Accessibility; WCAG 2.x AA):
 *
 * - `text`: body text, 4.5:1.
 * - `large`: text at 20 px and up, or 15 px and up at weight 600 or more, 3:1.
 * - `mark`: UI marks and graphics that carry meaning (speaker marks, status
 *   dots, focus ring, meters), 3:1.
 *
 * Components follow this table. Two rules come out of it:
 *
 * - `--lfe` is a mark colour, never a text colour: light `--lfe` on `--ground`
 *   is 4.2:1. Put the "LFE" or "Sub" label in `--ink` beside the mark.
 * - Text on a filled `--live` button is `--ground` (6.0:1 dark), never white
 *   (3.0:1 dark).
 *
 * `--line` is left out on purpose: it draws dividers, plan walls and input
 * borders, which sit next to a label or text that identifies the control. It
 * is about 1.4:1 by design (spec values).
 */

export type Token =
  | 'ground'
  | 'panel'
  | 'line'
  | 'ink'
  | 'muted'
  | 'live'
  | 'height'
  | 'lfe'
  | 'zone'
  | 'ok'
  | 'warn-bg'
  | 'error';

export type Use = 'text' | 'large' | 'mark';

export interface Pair {
  fg: Token;
  bg: Token;
  use: Use;
  why: string;
}

export const MIN_RATIO: Record<Use, number> = {
  text: 4.5,
  large: 3,
  mark: 3,
};

const surfaces = ['ground', 'panel'] as const;

export const PAIRS: readonly Pair[] = [
  ...surfaces.flatMap((bg): Pair[] => [
    { fg: 'ink', bg, use: 'text', why: 'body text' },
    { fg: 'muted', bg, use: 'text', why: 'secondary text' },
    { fg: 'live', bg, use: 'text', why: 'links and text buttons' },
    { fg: 'height', bg, use: 'text', why: 'height speaker labels' },
    { fg: 'zone', bg, use: 'text', why: 'stereo zone labels' },
    { fg: 'ok', bg, use: 'text', why: '"In sync", battery fine' },
    { fg: 'error', bg, use: 'text', why: 'error messages, low battery percent' },
    { fg: 'live', bg, use: 'mark', why: 'live speaker glow, focus ring, sliders' },
    { fg: 'height', bg, use: 'mark', why: 'height ring and marks' },
    { fg: 'lfe', bg, use: 'mark', why: 'subwoofer marks (label in --ink)' },
    { fg: 'zone', bg, use: 'mark', why: 'dashed zone borders' },
    { fg: 'ok', bg, use: 'mark', why: 'status dot' },
    { fg: 'error', bg, use: 'mark', why: 'status dot, battery glyph' },
    { fg: 'ink', bg, use: 'mark', why: 'speaker marks at rest' },
  ]),
  { fg: 'ground', bg: 'live', use: 'text', why: 'text on a filled main button' },
  { fg: 'ground', bg: 'ink', use: 'text', why: 'the open view in the navigation' },
  { fg: 'line', bg: 'ink', use: 'text', why: 'secondary text on what plays, in Sources' },
  { fg: 'ink', bg: 'warn-bg', use: 'text', why: 'rows that need attention' },
  { fg: 'muted', bg: 'warn-bg', use: 'text', why: 'secondary text in those rows' },
  { fg: 'error', bg: 'warn-bg', use: 'text', why: 'problem text in those rows' },
  { fg: 'live', bg: 'warn-bg', use: 'mark', why: 'focus ring in those rows' },
];
