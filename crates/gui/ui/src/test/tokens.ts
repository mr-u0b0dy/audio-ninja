import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import type { Token } from '../theme/usage';

export type Palette = Record<Token, string>;

export const TOKENS_CSS = resolve(import.meta.dirname, '../styles/tokens.css');
export const UI_SPEC = resolve(
  import.meta.dirname,
  '../../../../../docs-site/src/content/docs/design/ui-spec.md',
);

/** The body of the first `{ … }` block after `selector`, nested braces included. */
export function blockAfter(css: string, selector: string): string {
  const at = css.indexOf(selector);
  if (at < 0) {
    throw new Error(`Selector not found in tokens.css: ${selector}`);
  }
  const open = css.indexOf('{', at);
  let depth = 0;
  for (let i = open; i < css.length; i++) {
    if (css[i] === '{') depth++;
    if (css[i] === '}') depth--;
    if (depth === 0) {
      return css.slice(open + 1, i);
    }
  }
  throw new Error(`Unclosed block after ${selector}`);
}

/** Every `--name: #rrggbb;` in a block, with lower-case hex. */
export function colours(block: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of block.matchAll(/--([\w-]+):\s*(#[0-9a-fA-F]{6})\s*;/g)) {
    const [, name = '', hex = ''] = m;
    out[name] = hex.toLowerCase();
  }
  return out;
}

export function readThemes(): { light: Palette; dark: Palette; systemDark: Palette } {
  const css = readFileSync(TOKENS_CSS, 'utf8');
  return {
    light: colours(blockAfter(css, ":root[data-theme='light']")) as Palette,
    dark: colours(blockAfter(css, ":root[data-theme='dark']")) as Palette,
    systemDark: colours(blockAfter(css, ":root:not([data-theme='light'])")) as Palette,
  };
}

/** The Tokens table in ui-spec.md: token name → [light, dark]. */
export function readSpecTokens(): Record<string, [string, string]> {
  const md = readFileSync(UI_SPEC, 'utf8');
  const out: Record<string, [string, string]> = {};
  for (const m of md.matchAll(
    /^\| `--([\w-]+)` \| `(#[0-9A-Fa-f]{6})` \| `(#[0-9A-Fa-f]{6})` \|/gm,
  )) {
    const [, name = '', light = '', dark = ''] = m;
    out[name] = [light.toLowerCase(), dark.toLowerCase()];
  }
  return out;
}
