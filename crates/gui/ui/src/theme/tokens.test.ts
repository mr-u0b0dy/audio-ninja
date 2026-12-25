import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

import { describe, expect, it } from 'vitest';

import { readSpecTokens, readThemes } from '../test/tokens';

const SRC = join(import.meta.dirname, '..');

function sourceFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return sourceFiles(path);
    return /\.(css|ts|tsx)$/.test(name) ? [path] : [];
  });
}

describe('design tokens', () => {
  const { light, dark, systemDark } = readThemes();
  const spec = readSpecTokens();

  it('reads the twelve colour tokens from the spec', () => {
    expect(Object.keys(spec)).toHaveLength(12);
  });

  it('match the spec in the light theme', () => {
    const fromSpec = Object.fromEntries(Object.entries(spec).map(([k, [l]]) => [k, l]));
    expect(light).toEqual(fromSpec);
  });

  it('match the spec in the dark theme', () => {
    const fromSpec = Object.fromEntries(Object.entries(spec).map(([k, [, d]]) => [k, d]));
    expect(dark).toEqual(fromSpec);
  });

  it('use the same dark values for the system preference as for the explicit choice', () => {
    expect(systemDark).toEqual(dark);
  });

  it('are the only place raw colours are written', () => {
    const offenders = sourceFiles(SRC)
      .filter((path) => !/tokens\.css$|\.test\.tsx?$|[\\/]test[\\/]/.test(path))
      .filter((path) => /#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\(/.test(readFileSync(path, 'utf8')))
      .map((path) => relative(SRC, path));
    expect(offenders).toEqual([]);
  });
});
