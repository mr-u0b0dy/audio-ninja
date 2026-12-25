import { expect, it } from 'vitest';

import { describeFormat } from './format';

const room = [
  { kind: 'full_range' as const, elevation: 0 },
  { kind: 'subwoofer' as const, elevation: 0 },
];
const sound = (channels: number, sample_rate = 48_000) => ({ channels, sample_rate });

it('says what plays and where it goes', () => {
  expect(describeFormat(sound(2, 44_100), room, false)).toBe('Stereo → your 1.1 room. 44.1 kHz.');
  expect(describeFormat(sound(1), room, true)).toBe('Mono → headphones, binaural. 48 kHz.');
  expect(describeFormat(sound(8), undefined, false)).toBe('8 channels. 48 kHz.');
  expect(describeFormat(sound(0), room, false)).toBeNull();
  expect(describeFormat(undefined, room, false)).toBeNull();
});
