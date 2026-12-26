import { describe, expect, it } from 'vitest';

import { readPresets } from '../test/presets';
import {
  HEIGHT_RING,
  MARK,
  RING,
  canDrag,
  layerOf,
  layoutFormat,
  placementAt,
  planOf,
  spotAt,
} from './geometry';
import type { Mark, Speaker } from './geometry';

const speaker = (id: string, part: Partial<Speaker> = {}): Speaker => ({
  id,
  name: id,
  kind: 'full_range',
  azimuth: 0,
  elevation: 0,
  distance: 2,
  ...part,
});
const only = (part: Partial<Speaker>) => planOf([speaker('X', part)]).marks[0] as Mark;

describe('planOf', () => {
  it('has ahead at the top and positive azimuth on the right', () => {
    expect(only({ azimuth: 0 })).toMatchObject({ x: 0, y: -RING });
    expect(only({ azimuth: 90 })).toMatchObject({ x: RING, y: 0 });
    expect(only({ azimuth: -90 })).toMatchObject({ x: -RING, y: 0 });
    expect(only({ azimuth: 180 })).toMatchObject({ x: 0, y: RING });
  });

  it('puts each layer on its own ring', () => {
    const at = (elevation: number, kind: Speaker['kind'] = 'full_range') => {
      const { layer, y } = only({ elevation, kind });
      return [layer, -y];
    };
    expect(at(10)).toEqual(['ear', RING]);
    expect(at(30)).toEqual(['height', HEIGHT_RING]);
    expect(at(-30)[0]).toBe('low');
    expect(at(-30)[1]).toBeGreaterThan(RING);
    expect(at(0, 'subwoofer')[0]).toBe('sub');
    expect(at(0, 'subwoofer')[1]).toBeGreaterThan(RING);
  });

  it('keeps a speaker straight above off the seat', () => {
    const mark = only({ elevation: 90 });
    expect(Math.abs(mark.y)).toBeGreaterThan(MARK.height.h + 7);
  });

  it('draws ear-level distances to scale, never on top of the seat', () => {
    const { marks, unitsPerMetre } = planOf([
      speaker('far', { distance: 4 }),
      speaker('near', { distance: 3, azimuth: 90 }),
      speaker('close', { distance: 0.2, azimuth: 180 }),
      speaker('sub', { distance: 9, kind: 'subwoofer', azimuth: -90 }),
    ]);
    const at = Object.fromEntries(marks.map((m) => [m.id, m]));
    expect(unitsPerMetre).toBe(RING / 4);
    expect(at.far?.y).toBe(-RING);
    expect(at.near?.x).toBe(3 * unitsPerMetre);
    expect(at.close?.y).toBe(RING / 2);
  });

  it('survives distances that make no sense, and no speakers', () => {
    expect(only({ distance: 0 }).y).toBe(-RING);
    expect(only({ distance: NaN }).y).toBe(-RING);
    expect(planOf([])).toMatchObject({ marks: [], unitsPerMetre: RING });
  });

  it('is in reading order', () => {
    const ids = planOf([
      speaker('RR', { azimuth: 135 }),
      speaker('FR', { azimuth: 30 }),
      speaker('RL', { azimuth: -135 }),
      speaker('FL', { azimuth: -30 }),
      speaker('C'),
    ]).marks.map((m) => m.id);
    expect(ids).toEqual(['C', 'FL', 'FR', 'RL', 'RR']);
  });

  it('labels with short ids, else with the name', () => {
    expect(only({ name: 'Front left' }).label.text).toBe('X');
    const label = (name: string) => planOf([speaker('speaker-1', { name })]).marks[0]?.label.text;
    expect(label('Sofa left')).toBe('Sofa left');
    expect(label('Behind the bookcase')).toBe('Behind the …');
  });
});

describe.each(readPresets())('the plan of $name', ({ speakers }) => {
  const { marks, viewBox } = planOf(speakers);
  const inside = (x: number, y: number) =>
    x >= viewBox.x &&
    x <= viewBox.x + viewBox.width &&
    y >= viewBox.y &&
    y <= viewBox.y + viewBox.height;

  it('has every speaker once, inside the drawing, over no other', () => {
    expect(marks.map((m) => m.id).sort()).toEqual(speakers.map((s) => s.id).sort());
    for (const [i, a] of marks.entries()) {
      expect(inside(a.x, a.y)).toBe(true);
      for (const b of marks.slice(i + 1)) {
        const apart =
          Math.abs(a.x - b.x) >= MARK[a.layer].w + MARK[b.layer].w ||
          Math.abs(a.y - b.y) >= MARK[a.layer].h + MARK[b.layer].h;
        // Round marks and diamonds don't fill their boxes.
        const far = Math.hypot(a.x - b.x, a.y - b.y) >= MARK[a.layer].w + MARK[b.layer].w;
        expect(apart || far, `${a.id} and ${b.id}`).toBe(true);
      }
    }
  });

  it('has labels that cover no speaker', () => {
    for (const { id, x, y, label } of marks) {
      const at = { x: x + label.dx, y: y + label.dy };
      expect(inside(at.x, at.y)).toBe(true);
      const half = label.text.length * 3.5;
      const middle = at.x + { start: half, middle: 0, end: -half }[label.anchor];
      for (const other of marks) {
        const { w, h } = MARK[other.layer];
        const covers =
          Math.abs(middle - other.x) < w + half && Math.abs(at.y - 4 - other.y) < h + 5;
        expect(covers, `the label of ${id} on ${other.id}`).toBe(false);
      }
    }
  });
});

describe('spotAt', () => {
  const plan = planOf([speaker('C', { distance: 2 })]);
  const box = { left: 100, top: 50, width: 2 * plan.viewBox.width, height: plan.viewBox.height };

  it('finds the place in metres, wherever the drawing sits in its box', () => {
    const middle = { x: 100 + box.width / 2, y: 50 + box.height / 2 };
    const seat = spotAt(middle, box, plan);
    expect(seat.x).toBeCloseTo(0);
    expect(seat.y).toBeCloseTo(0);
    const right = spotAt({ ...middle, x: middle.x + RING / 2 }, box, plan);
    expect(right.x).toBeCloseTo(1);
    const ahead = spotAt({ ...middle, y: middle.y - RING }, box, plan);
    expect(ahead.y).toBeCloseTo(2);
  });
});

it('names layouts the usual way', () => {
  const format = (...of: ['ear' | 'height' | 'low' | 'sub', number][]) =>
    layoutFormat(
      of.flatMap(([layer, n]) =>
        Array.from({ length: n }, () => ({
          kind: layer === 'sub' ? ('subwoofer' as const) : ('full_range' as const),
          elevation: { ear: 0, height: 45, low: -30, sub: 0 }[layer],
        })),
      ),
    );
  expect(format(['ear', 2])).toBe('2.0');
  expect(format(['ear', 7], ['sub', 1], ['height', 4])).toBe('7.1.4');
  expect(format(['ear', 10], ['sub', 2], ['height', 9], ['low', 3])).toBe('10.2.9.3');
  expect(format(['ear', 5], ['sub', 1], ['low', 1])).toBe('5.1.0.1');
  expect(layerOf({ kind: 'subwoofer', elevation: 45 })).toBe('sub');
});

describe('placementAt', () => {
  const room = [speaker('L', { azimuth: -30 }), speaker('R', { azimuth: 30, distance: 1.5 })];
  const plan = planOf(room);
  const [left, right] = room as [Speaker, Speaker];
  const at = (azimuth: number, distance: number) => ({
    x: distance * Math.sin((azimuth * Math.PI) / 180),
    y: distance * Math.cos((azimuth * Math.PI) / 180),
  });

  it('turns a place on the plan into an angle and a distance', () => {
    expect(placementAt(right, at(110, 1.2), plan)).toEqual({ azimuth: 110, distance: 1.2 });
    expect(placementAt(right, at(180, 1.2), plan).azimuth).toBe(180);
  });

  it('keeps the distance while it goes round the seat', () => {
    expect(placementAt(right, at(80, 1.55), plan)).toEqual({ azimuth: 80, distance: 1.5 });
  });

  it('stays where the plan can draw it', () => {
    expect(placementAt(left, at(0, 0.1), plan).distance).toBe(1);
    expect(placementAt(left, at(0, 9), plan).distance).toBe(2.4);
    const height = speaker('T', { elevation: 45 });
    expect(placementAt(height, at(0, 9), plan).distance).toBe(2);
    expect(canDrag(height)).toBe(true);
    expect(canDrag(speaker('TC', { elevation: 90 }))).toBe(false);
  });

  it('puts the mark under the pointer, at the scale the drag started with', () => {
    const moved = { ...left, ...placementAt(left, at(-90, 2.3), plan) };
    const held = planOf([moved, right], plan);
    expect(held.viewBox).toEqual(plan.viewBox);
    expect(held.marks.find((m) => m.id === 'L')?.x).toBeCloseTo((-2.3 * RING) / 2, 0);
    // Let go: the farthest speaker is on the ring again.
    expect(planOf([moved, right]).marks.find((m) => m.id === 'L')?.x).toBe(-RING);
  });
});
