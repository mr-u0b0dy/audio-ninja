import { describe, expect, it } from 'vitest';

import type { Schemas } from '../../api';
import { humOf, tonesOf } from './humWords';

type Status = Schemas['AntiNoise']['status'];

const status = (some: Partial<Status>): Status => ({
  state: 'listening',
  problem: null,
  stopped: null,
  listening_to: null,
  tones: [],
  speakers: [],
  ...some,
});

describe('a hum in words', () => {
  it('says what is done about it', () => {
    expect(humOf(status({}))).toBe('Listening for a steady hum');
    expect(humOf(status({ state: 'paused', problem: 'something plays' }))).toBe(
      'Paused: something plays',
    );
    expect(humOf(status({ state: 'cancelling', speakers: ['Sub', 'Left'] }))).toBe(
      'Playing its opposite on Sub, Left',
    );
  });

  it('says how much quieter it is only once something is played against it', () => {
    const tones = [
      { hz: 59.9, quieter_db: 21.4 },
      { hz: 120.1, quieter_db: -0.3 },
    ];
    expect(tonesOf(status({}))).toBe('—');
    expect(tonesOf(status({ state: 'measuring', tones }))).toBe('60 Hz, 120 Hz');
    expect(tonesOf(status({ state: 'cancelling', tones }))).toBe(
      '60 Hz 21 dB quieter, 120 Hz as loud as before',
    );
  });
});
