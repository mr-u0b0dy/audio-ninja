import { describe, expect, it } from 'vitest';

import { readThemes } from '../test/tokens';
import { contrastRatio } from './contrast';
import { MIN_RATIO, PAIRS } from './usage';

const themes = readThemes();

describe('contrast ratio', () => {
  it('is 21:1 for black on white and 1:1 for a colour on itself', () => {
    expect(contrastRatio('#000000', '#ffffff')).toBeCloseTo(21, 5);
    expect(contrastRatio('#2a44e8', '#2a44e8')).toBeCloseTo(1, 5);
  });
});

describe.each([
  ['light', themes.light],
  ['dark', themes.dark],
] as const)('%s theme', (_name, palette) => {
  it.each(PAIRS.map((p) => [`--${p.fg} on --${p.bg} as ${p.use} (${p.why})`, p] as const))(
    '%s',
    (_label, pair) => {
      const ratio = contrastRatio(palette[pair.fg], palette[pair.bg]);
      expect(ratio).toBeGreaterThanOrEqual(MIN_RATIO[pair.use]);
    },
  );
});

describe('rules the usage table depends on', () => {
  it('light --lfe on --ground fails as text, so the LFE label uses --ink', () => {
    expect(contrastRatio(themes.light.lfe, themes.light.ground)).toBeLessThan(MIN_RATIO.text);
    expect(PAIRS.some((p) => p.fg === 'lfe' && p.use === 'text')).toBe(false);
  });

  it('white on a dark --live button fails, so button text uses --ground', () => {
    expect(contrastRatio('#ffffff', themes.dark.live)).toBeLessThan(MIN_RATIO.text);
    expect(contrastRatio(themes.dark.ground, themes.dark.live)).toBeGreaterThanOrEqual(
      MIN_RATIO.text,
    );
  });
});
