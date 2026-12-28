import { describe, expect, it } from 'vitest';

import type { RunStatus } from './run';
import {
  allPlayed,
  duration,
  isStale,
  meterShare,
  microphones,
  runSeconds,
  sentence,
  turnOf,
} from './run';
import { PLOT, bandGain, pathOf, responseOf, xOf, yOf } from './response';
import { result } from '../test/calibration';

const running = (
  current_speaker: string | null,
  progress: number,
  step: RunStatus['step'] = current_speaker === null ? null : 'sweep',
) => ({ current_speaker, progress, step, speakers: ['FL', 'FR'] }) as RunStatus;

describe('whose turn it is', () => {
  it('counts the speakers, and the first one again at the end', () => {
    expect(turnOf(running(null, 0))).toBeNull();
    expect(turnOf(running('FL', 0.1))).toEqual({ index: 0, id: 'FL', again: false });
    expect(turnOf(running('FR', 0.5))).toEqual({ index: 1, id: 'FR', again: false });
    expect(turnOf(running('FL', 0.7, 'check'))).toEqual({ index: 2, id: 'FL', again: true });
  });

  it('is nobody’s once all have played, before the daemon says so', () => {
    expect(allPlayed(running(null, 0))).toBe(false);
    expect(allPlayed(running('FL', 0.89))).toBe(false);
    expect(allPlayed(running(null, 0.9))).toBe(true);
    expect(allPlayed({ ...running(null, 0), state: 'analyzing' })).toBe(true);
  });

  it('takes a moment of quiet and the tones for each speaker, and one tone more', () => {
    expect(runSeconds(6, 3, 1)).toBe(6 * (2 + 4) + 4);
    expect(runSeconds(2, 3, 3)).toBe(2 * (2 + 3 * 4) + 4);
  });

  it('is told in seconds, and in minutes when it takes that long', () => {
    expect(duration(46)).toBe('46 seconds');
    expect(duration(89)).toBe('89 seconds');
    expect(duration(90)).toBe('2 minutes');
    expect(duration(200)).toBe('3 minutes');
  });
});

it('the microphone’s meter goes from −90 dBFS to full scale', () => {
  expect([-120, -90, -45, 0, 3].map(meterShare)).toEqual([0, 0, 0.5, 1, 1]);
});

it('microphones go by the bare name the daemon finds them by', () => {
  const devices = [
    { id: 'System Audio Loopback (loopback)', device_type: 'loopback' },
    { id: 'Monitor of Speakers (monitor)', device_type: 'monitor' },
    { id: 'UMIK-1 (hw:2,0) (usb-audio)', device_type: 'hw:2,0' },
    { id: 'Built-in Mic (microphone)', device_type: 'microphone' },
    { id: 'Built-in Mic (microphone)', device_type: 'microphone' },
  ];
  expect(microphones(devices)).toEqual(['UMIK-1 (hw:2,0)', 'Built-in Mic']);
});

it('messages say the speaker’s name', () => {
  const speakers = [{ id: 'SL', name: 'Side left' }];
  expect(sentence('speaker SL was not heard', speakers)).toBe('Side left was not heard.');
  expect(sentence('speaker XX was not heard', speakers)).toBe('Speaker XX was not heard.');
  expect(sentence('did the microphone move?', speakers)).toBe('Did the microphone move?');
});

it('a result is stale when a speaker is gone', () => {
  expect(isStale([result('FL')], ['FL', 'FR'])).toBe(false);
  expect(isStale([result('SL')], ['FL', 'FR'])).toBe(true);
});

describe('the response', () => {
  const band = { freq_hz: 60, gain_db: -6, q: 4 };

  it('has the band’s full gain at its centre and none far away', () => {
    expect(bandGain(band, 60, 48_000)).toBeCloseTo(-6, 5);
    expect(bandGain(band, 2_000, 48_000)).toBeCloseTo(0, 2);
  });

  it('is shown against the speaker’s level, before and after', () => {
    const points = responseOf(
      result('FL', { level_db: -30, peq: [band], response: { freqs: [60, 1000], db: [-22, -30] } }),
      48_000,
    );
    expect(points[0]?.before).toBe(8);
    expect(points[0]?.after).toBeCloseTo(2, 5);
    expect(points[1]?.after).toBeCloseTo(0, 1);
  });

  it('fits the plot', () => {
    expect([xOf(20), xOf(20_000)]).toEqual([0, PLOT.width]);
    expect([yOf(99), yOf(-99)]).toEqual([0, PLOT.height]);
    const at = (freq: number) => ({ freq, before: 0, after: 0 });
    expect(pathOf([at(10), at(20), at(20_000), at(22_000)], 'before')).toMatch(
      /^M0\.0 \S+L520\.0 \S+$/,
    );
  });
});
