import { expect, it } from 'vitest';

import type { Schemas } from '../../api';
import { MockDaemon } from '../../test/mockDaemon';
import { dropIndex, moved, splitQueue } from './queueRows';

const { transport: stopped, receivers: nobody } = new MockDaemon().topics;
const items: Schemas['QueueItem'][] = [
  { id: 'a', file: '/music/One.flac' },
  { id: 'b', library: 'music/Album/Two.flac', title: 'Two, live' },
  { id: 'c', url: 'http://radio.example/main' },
  { id: 'd', file: '/music/Four.flac' },
];
const queue = (at: number | null): Schemas['QueueView'] => ({
  items,
  current: at === null ? null : (items[at]?.id ?? null),
  current_index: at,
  shuffle: false,
  repeat: 'off',
});
const ids = (rows: readonly Schemas['QueueItem'][]) => rows.map((i) => i.id).join('');
const split = (at: number | null, transport: Schemas['PlaybackStatus'], active = nobody) => {
  const { played, next } = splitQueue(queue(at), transport, active);
  return [ids(played), ids(next)];
};

it('leaves out the item that is loaded, which has a place of its own', () => {
  expect(split(1, { ...stopped, file: '/srv/Album/Two.flac' })).toEqual(['a', 'cd']);
  const stream = { url: 'http://radio.example/main' } as Schemas['NetStreamStatus'];
  expect(split(2, { ...stopped, stream })).toEqual(['ab', 'd']);
});

it('keeps the current item among the next ones while something else is loaded, or nothing', () => {
  expect(split(1, stopped)).toEqual(['a', 'bcd']);
  expect(split(1, { ...stopped, file: '/elsewhere/Other.flac' })).toEqual(['a', 'bcd']);
  const stream = { url: 'http://radio.example/main' } as Schemas['NetStreamStatus'];
  const phone = { receiver: 'dlna', sender: { address: '192.168.1.9' }, track: {} };
  expect(split(2, { ...stopped, stream }, { ...nobody, active: phone })).toEqual(['ab', 'cd']);
});

it('has played nothing while nothing is current', () => {
  expect(split(null, stopped)).toEqual(['', 'abcd']);
  expect(splitQueue(undefined, undefined, undefined)).toEqual({ played: [], next: [] });
});

it('moves an item to another place', () => {
  expect(ids(moved(items, 'a', 2))).toBe('bcad');
  expect(ids(moved(items, 'd', 0))).toBe('dabc');
  expect(ids(moved(items, 'b', 1))).toBe('abcd');
  expect(ids(moved(items, 'gone', 1))).toBe('abcd');
});

it('drops an item between the rows whose middles it lies between', () => {
  const middles = [20, 60, 100, 140];
  expect(dropIndex(middles, 0, 20)).toBe(0);
  expect(dropIndex(middles, 0, 61)).toBe(1);
  expect(dropIndex(middles, 0, 500)).toBe(3);
  expect(dropIndex(middles, 3, 90)).toBe(2);
  expect(dropIndex(middles, 3, -50)).toBe(0);
});
