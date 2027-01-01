import { expect, it } from 'vitest';

import { describePlace, seatAt } from './seats';

it('takes a tap in steps of 5 cm, and one near the main seat as that', () => {
  expect(seatAt({ x: -1.213, y: 0.288 })).toEqual({ x: -1.2, y: 0.3 });
  expect(seatAt({ x: 0.1, y: -0.08 })).toEqual({ x: 0, y: 0 });
  // The arrow keys go in steps smaller than that.
  expect(seatAt({ x: 0.1, y: 0 }, 0)).toEqual({ x: 0.1, y: 0 });
});

it('stays as close as the daemon allows', () => {
  const { x, y } = seatAt({ x: 30, y: -40 });
  expect(Math.hypot(x, y)).toBeLessThanOrEqual(10);
  expect(Math.hypot(x, y)).toBeGreaterThan(9.8);
  expect(x / y).toBeCloseTo(-0.75, 2);
});

it('says where a place is', () => {
  expect(describePlace({ x: -1.2, y: 0.3 })).toBe('1.2 m left, 0.3 m ahead');
  expect(describePlace({ x: 0.85, y: 0 })).toBe('0.85 m right');
  expect(describePlace({ x: 0, y: -1 })).toBe('1 m back');
  expect(describePlace({ x: 0, y: 0 })).toBe('the main seat');
});
