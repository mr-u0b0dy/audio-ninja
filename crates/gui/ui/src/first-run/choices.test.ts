import { describe, expect, it } from 'vitest';

import { readPresets } from '../test/presets';
import { alsa, hdmi, presets, sink, speakers } from '../test/room';
import { NETWORK_ID, fitting, outputChoices, routesFor, suggest, swapRoutes } from './choices';
import type { OutputChoice } from './choices';

const stereo = sink('cpal:Built-in', 'local_device', 'Built-in', 2);
/** As most HDMI outputs are: stereo until routes ask for more. */
const shy = { ...hdmi, channels: 2 };
const silent = sink('null:8', 'null', 'No output', 8);
const den = sink('snapcast:den', 'snapcast', 'den-pi (Snapcast)', 1);
const rear = sink('rtp:rear', 'network_speaker', 'rear (network speaker)', 1);
const all = presets().presets;
const only = (...sinks: (typeof hdmi)[]): OutputChoice => {
  const [first] = outputChoices(sinks);
  if (!first) throw new Error('no choice');
  return first;
};

describe('the outputs to choose from', () => {
  it('are named and described in everyday words', () => {
    expect(outputChoices([hdmi, stereo, den, rear, silent])).toMatchObject([
      { name: 'HDMI', detail: '8 channels. Good for 5.1 or 7.1' },
      { name: 'Built-in', detail: 'Stereo' },
      {
        id: NETWORK_ID,
        name: '2 network speakers',
        detail: '1 Snapcast, 1 Audio Ninja. Say which is which in the next step',
        slots: [
          { sinkId: 'snapcast:den', channel: 0 },
          { sinkId: 'rtp:rear', channel: 0 },
        ],
      },
    ]);
  });

  it('leave out what cannot play a speaker now', () => {
    const away = sink('snapcast:x', 'snapcast', 'x (Snapcast, not connected)', 1);
    const zone = sink('dlna:k', 'dlna', 'Kitchen (DLNA, stereo zone)', 2);
    expect(outputChoices([away, zone])).toEqual([]);
    expect(outputChoices([den, rear], [{ id: rear.id, mode: 'binaural' }])).toMatchObject([
      { name: '1 network speaker' },
    ]);
  });

  it('are the test output when there is nothing else', () => {
    expect(outputChoices([silent])).toMatchObject([{ name: 'Test output, no sound' }]);
  });
});

describe('the layouts', () => {
  it('that fit have no more speakers than the output has channels', () => {
    expect(fitting(all, only(stereo)).map((p) => p.id)).toEqual(['stereo']);
    expect(fitting(all, only(hdmi)).map((p) => p.id)).toEqual(['stereo', '2.1', '5.1']);
  });

  it('suggested are the usual ones', () => {
    expect(suggest(all, only(hdmi))?.id).toBe('5.1');
    expect(suggest(all, only(stereo))?.id).toBe('stereo');
    expect(suggest(all, only(den, rear))?.id).toBe('stereo');
    expect(suggest(all, only(den))).toBeUndefined();
  });

  it('suggested go by the speakers of an output that takes any number of channels', () => {
    const pair = only(alsa(2));
    expect(pair.detail).toBe('Stereo');
    expect(suggest(all, pair)?.id).toBe('stereo');
    expect(fitting(all, pair).map((p) => p.id)).toContain('5.1');
    const six = only(alsa(6));
    expect(six.detail).toBe('6 channels. Good for 5.1');
    expect(suggest(all, six)?.id).toBe('5.1');
    const routes = routesFor({ speakers: speakers('FL', 'FR', 'C', 'LFE', 'SL', 'SR') }, six);
    expect(routes.map((r) => r.channel)).toEqual([0, 1, 4, 5, 2, 3]);
  });
});

describe('the wiring', () => {
  const surround = { speakers: speakers('FL', 'FR', 'C', 'LFE', 'SL', 'SR') };

  it('is the daemon’s own where the output has the channels', () => {
    expect(routesFor(surround, only(hdmi))).toEqual([]);
  });

  it('opens an output wider that is stereo by itself', () => {
    expect(routesFor(surround, only(shy)).map((r) => [r.speaker_id, r.channel])).toEqual([
      ['FL', 0],
      ['FR', 1],
      ['C', 2],
      ['LFE', 3],
      ['SL', 4],
      ['SR', 5],
    ]);
    // 7.1 has its backs before its sides, whatever order the layout has.
    const sides = readPresets().find((p) => p.name === '7.1')?.speakers ?? [];
    const seven = {
      speakers: speakers(...sides.map((s) => s.id)).map((s, i) => ({ ...s, ...sides[i] })),
    };
    expect(routesFor(seven, only(shy)).map((r) => `${r.speaker_id}${r.channel}`)).toEqual([
      'FL0',
      'FR1',
      'C2',
      'LFE3',
      'SL6',
      'SR7',
      'RL4',
      'RR5',
    ]);
  });

  it('gives each network speaker one, and swaps them', () => {
    const routes = routesFor({ speakers: speakers('FL', 'FR') }, only(den, rear));
    expect(routes.map((r) => [r.speaker_id, r.sink_id])).toEqual([
      ['FL', 'snapcast:den'],
      ['FR', 'rtp:rear'],
    ]);
    const swapped = swapRoutes(routes, 'FL', { sink_id: 'rtp:rear', channel: 0 });
    expect(swapped.map((r) => [r.speaker_id, r.sink_id])).toEqual([
      ['FL', 'rtp:rear'],
      ['FR', 'snapcast:den'],
    ]);
    // An output nobody played on is just taken.
    expect(swapRoutes(routes, 'FR', { sink_id: 'rtp:new', channel: 0 })[1]?.sink_id).toBe(
      'rtp:new',
    );
    expect(swapRoutes(routes, 'C', { sink_id: 'rtp:new', channel: 0 })).toEqual(routes);
  });
});
