import { expect, it } from 'vitest';

import { describePlace, formatDb, formatNumber, listNames, parseNumber } from './words';

it('writes numbers with a real minus sign and reads them back as typed', () => {
  expect(formatNumber(-45, 0)).toBe('−45');
  expect(formatNumber(-0.04, 1)).toBe('0.0');
  expect([formatDb(2), formatDb(-0.5), formatDb(0.01)]).toEqual(['+2.0 dB', '−0.5 dB', '0.0 dB']);
  expect(['−45°', '-45', ' +30 ° ', '2,4'].map((t) => parseNumber(t, '°'))).toEqual([
    -45, -45, 30, 2.4,
  ]);
  expect(parseNumber('2.4 m', ' m')).toBe(2.4);
  expect(['', 'far', '1e3', '2 m'].map((t) => parseNumber(t, '°'))).toEqual([
    null,
    null,
    null,
    null,
  ]);
});

it('says where a speaker stands', () => {
  const at = (azimuth: number, elevation = 0) =>
    describePlace({ id: 'X', name: '', kind: 'full_range', azimuth, elevation, distance: 2.55 });
  expect(at(-110)).toBe('X · 110° left · 2.5 m');
  expect(at(0, 45)).toBe('X · straight ahead · 45° up · 2.5 m');
  expect(at(180, -30)).toBe('X · straight behind · 30° down · 2.5 m');
});

it('lists a few names and counts the rest', () => {
  expect(listNames(['A'])).toBe('A');
  expect(listNames(['A', 'B', 'C'])).toBe('A, B and C');
  expect(listNames(['A', 'B', 'C', 'D', 'E'])).toBe('A, B and 3 more');
});
