import { describe, expect, it } from 'vitest';

import {
  MODES,
  describeCorrection,
  describeEars,
  isDefault,
  loudnessAt,
  lufsOf,
  mixName,
  modeOf,
} from './settings';
import type { Processing } from './settings';

const plain: Processing = {
  loudness: null,
  drc: null,
  headroom_db: 3,
  binaural: false,
  ears: 'measured',
  volume_db: -12,
  spread: 'front',
};

describe('the loudness target', () => {
  it.each([
    [null, null],
    ['television', -23],
    ['streaming_music', -14],
    ['film_theatrical', -27],
    ['film_home', -20],
    [{ custom: { lufs: -18 } }, -18],
  ] as const)('%j is %s LUFS, and back', (loudness, lufs) => {
    expect(lufsOf(loudness)).toBe(lufs);
    if (lufs !== null) expect(loudnessAt(lufs)).toEqual(loudness);
  });
});

describe('modes', () => {
  it('are recognised by what they set', () => {
    for (const mode of MODES) expect(modeOf(mode.sets)).toBe(mode);
    expect(modeOf({ loudness: { custom: { lufs: -23 } }, drc: 'cinema' })?.id).toBe('movie');
    expect(modeOf({ loudness: { custom: { lufs: -19 } }, drc: 'cinema' })).toBeNull();
    expect(modeOf({ loudness: 'television' })).toBeNull();
  });

  it('start as Music, and the volume is no part of the defaults', () => {
    expect(modeOf(plain)?.id).toBe('music');
    expect(isDefault(plain)).toBe(true);
    expect(isDefault({ ...plain, spread: 'fill' })).toBe(false);
    expect(isDefault({ ...plain, drc: 'music' })).toBe(false);
  });
});

describe('ears', () => {
  it('that were only measured at ear height say so', () => {
    const about = { name: 'x', license: '', directions: 360, lowest: 0, highest: 0 };
    const ears = { measured: about, own: about };
    expect(describeEars('own', ears)).toMatch(/Heights weren’t measured/);
    expect(describeEars('own', { ...ears, own: { ...about, highest: 60 } })).toMatch(/above/);
  });
});

describe('room correction', () => {
  const route = (speaker_id: string, part = {}) => ({
    speaker_id,
    sink_id: 'null:2',
    channel: 0,
    trim_db: 0,
    delay_ms: 0,
    ...part,
  });
  const describeRoutes = (...routes: ReturnType<typeof route>[]) =>
    describeCorrection({ layout_speakers: ['FL', 'FR'], routes });

  it('says what is set and for how many speakers', () => {
    expect(describeRoutes()).toBeNull();
    expect(describeRoutes(route('FL'), route('FR'))).toBeNull();
    expect(describeRoutes(route('FL', { delay_ms: 2 }), route('FR'))).toBe(
      'Delays for 1 of 2 speakers.',
    );
    const peq = [{ freq_hz: 60, gain_db: -6, q: 4 }];
    expect(describeRoutes(route('FL', { delay_ms: 2, peq }), route('FR', { trim_db: -1 }))).toBe(
      'Delays, levels and EQ for all 2 speakers.',
    );
  });

  it('leaves out speakers of another layout', () => {
    expect(describeRoutes(route('SL', { trim_db: -3 }))).toBeNull();
  });
});

describe('the name of an IAMF mix', () => {
  const names = [
    { language: 'en-us', name: 'Commentary' },
    { language: 'de', name: 'Kommentar' },
  ];
  it('is in the language of the reader, or the first there is', () => {
    expect(mixName({ id: 1, names }, 'de-AT')).toBe('Kommentar');
    expect(mixName({ id: 1, names }, 'en-GB')).toBe('Commentary');
    expect(mixName({ id: 1, names }, 'fr')).toBe('Commentary');
    expect(mixName({ id: 12, names: [] }, 'en')).toBe('Mix 12');
  });
});
