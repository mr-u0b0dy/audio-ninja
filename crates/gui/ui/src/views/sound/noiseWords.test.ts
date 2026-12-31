import { describe, expect, it } from 'vitest';

import type { Schemas } from '../../api';
import { boostOf, microphones, noiseOf } from './noiseWords';

const status = (part: Partial<Schemas['RoomNoise']['status']>) => ({
  state: 'listening' as const,
  problem: null,
  listening_to: 'USB Mic',
  noise_risen_db: 0,
  music_above_noise_db: 20,
  boost_db: 0,
  at_full_volume: false,
  ...part,
});

describe('room noise in words', () => {
  it('says how noisy it is', () => {
    expect(noiseOf(status({ state: 'waiting' }))).toBe('Not listening: nothing plays');
    expect(noiseOf(status({ state: 'learning' }))).toMatch(/^Learning/);
    expect(noiseOf(status({ state: 'unavailable', noise_risen_db: null }))).toBe('—');
    expect(noiseOf(status({ noise_risen_db: 2.6 }))).toBe('As quiet as it gets');
    expect(noiseOf(status({ noise_risen_db: 9 }))).toBe('Too quiet to matter');
    const loud = status({ noise_risen_db: 14.4, music_above_noise_db: 3 });
    expect(noiseOf(loud)).toBe('14 dB above the quietest');
  });

  it('says how much louder it plays', () => {
    expect(boostOf(status({}))).toBe('As loud as the volume says');
    expect(boostOf(status({ boost_db: 4.25 }))).toMatch(/^4\.[23] dB louder$/);
    expect(boostOf(status({ boost_db: 2, at_full_volume: true }))).toMatch(/all the way up$/);
  });
});

describe('the microphones', () => {
  const input = (name: string, device_type: string, available = true) =>
    ({ name, device_type, available }) as Schemas['InputDeviceInfo'];
  const inputs = [
    input('USB Mic', 'microphone'),
    input('System audio', 'loopback'),
    input('Monitor of Speakers', 'monitor'),
    input('Old Mic', 'microphone', false),
  ];

  it('are those that hear the room', () => {
    expect(microphones(inputs, '')).toEqual(['USB Mic']);
  });

  it('keep the chosen one while it is unplugged', () => {
    expect(microphones(inputs, 'Old Mic')).toEqual(['USB Mic', 'Old Mic']);
  });
});
