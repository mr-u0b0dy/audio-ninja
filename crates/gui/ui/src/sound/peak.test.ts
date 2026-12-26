import { expect, it } from 'vitest';

import type { Schemas } from '../api';
import { hold, peakOf } from './peak';

const level = (peak_db: number) => ({ peak_db, rms_db: peak_db - 3, clipped: false });
const meters = (...peaks: number[]) =>
  ({ channels: peaks.map(level), speakers: [] }) as unknown as Schemas['AudioLevels'];

it('is the loudest channel, held for a second', () => {
  expect(peakOf(meters(-12, -4, -30))).toBe(-4);
  expect(peakOf(meters())).toBe(-Infinity);
  let held = hold({ meters: undefined, recent: [] }, meters(-4));
  for (let i = 0; i < 9; i++) held = hold(held, meters(-20));
  expect(Math.max(...held.recent)).toBe(-4);
  expect(Math.max(...hold(held, meters(-20)).recent)).toBe(-20);
  expect(hold(held, undefined).recent).toEqual([]);
});
