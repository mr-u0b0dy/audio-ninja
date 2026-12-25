import { expect, it } from 'vitest';

import { MockDaemon } from '../test/mockDaemon';
import { NOTHING_HEARD, hear } from './levels';

const meters = (rms_db: number) => ({
  ...new MockDaemon().topics.meters,
  speakers: [{ speaker_id: 'FL', peak_db: rms_db, rms_db, clipped: false }],
});

it('calls a speaker quiet only after a second without sound', () => {
  let heard = hear(NOTHING_HEARD, meters(-120));
  expect(heard.levels?.FL?.playing).toBe(false);
  heard = hear(heard, meters(-20));
  expect(heard.levels?.FL).toEqual({ db: -20, playing: true });
  for (let i = 0; i < 9; i++) heard = hear(heard, meters(-90));
  expect(heard.levels?.FL).toEqual({ db: -90, playing: true });
  heard = hear(heard, meters(-90));
  expect(heard.levels?.FL?.playing).toBe(false);
});

it('forgets everything when the meters stop', () => {
  expect(hear(hear(NOTHING_HEARD, meters(-20)), undefined)).toBe(NOTHING_HEARD);
});
