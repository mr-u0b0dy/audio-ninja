import { describe, expect, it } from 'vitest';

import type { Schemas } from '../api';
import { alsa, hdmi, sink, speakers } from '../test/room';
import { autoChannels, changeRoutes, describeDelay, outputName, wiringOf } from './wiring';
import type { WiringSource } from './wiring';

const denPi = sink('snapcast:den', 'snapcast', 'den-pi (Snapcast)', 1);

function source(part: Partial<WiringSource> = {}): WiringSource {
  return {
    layout: { speakers: speakers('FL', 'FR', 'C') },
    speakers: { routing_mode: 'auto', routes: [] },
    storedRoutes: undefined,
    sinks: [hdmi, denPi],
    defaultSink: hdmi.id,
    active: [],
    ...part,
  };
}
const manual = (routes: Schemas['Route'][], part: Partial<WiringSource> = {}) =>
  source({ speakers: { routing_mode: 'manual', routes }, ...part });
const wired = (from: WiringSource) =>
  wiringOf(from).speakers.map((s) => [s.id, s.state, s.problem, s.output]);
const route = (
  speaker_id: string,
  sink_id: string,
  channel = 0,
  part: Partial<Schemas['Route']> = {},
): Schemas['Route'] => ({ speaker_id, sink_id, channel, trim_db: 0, delay_ms: 0, ...part });
const KEEP = { channel: 0, trimDb: 0, delayMs: 0 };

describe('outputName', () => {
  it.each([
    ['local_device', 'HDMI 1', 'This computer · HDMI 1', null],
    ['snapcast', 'den-pi (Snapcast)', 'Snapcast · den-pi', null],
    ['snapcast', 'den-pi (Snapcast, not connected)', 'Snapcast · den-pi', 'not connected'],
    ['network_speaker', 'rear (left) (network speaker)', 'Audio Ninja speaker · rear (left)', null],
    ['network_speaker', 'Phone (headphones)', 'Audio Ninja speaker · Phone', null],
    ['sendspin', 'attic (Sendspin, not connected)', 'Sendspin · attic', 'not connected'],
    ['dlna', 'Sonos (DLNA, stereo zone, not seen)', 'DLNA · Sonos', 'not seen'],
    ['cast', 'Den (Google Cast, stereo zone)', 'Google Cast · Den', null],
    ['aes67', 'AES67 stream "amp" (8 ch)', 'AES67 · amp', null],
    [
      'http_stream',
      'HTTP stream "kitchen" (stereo zone, 1 listening)',
      'Network stream · kitchen',
      null,
    ],
    ['null', 'Null output (8 ch)', 'Test output, no sound', null],
  ] as const)('%s %s', (kind, name, text, trouble) => {
    expect(outputName({ kind, name })).toEqual({ text, trouble });
  });
});

describe('wiringOf', () => {
  it('gives out the channels of one output when automatic', () => {
    expect(wired(source())).toEqual([
      ['FL', 'ok', null, 'This computer · HDMI, channel 1'],
      ['FR', 'ok', null, 'This computer · HDMI, channel 2'],
      ['C', 'ok', null, 'This computer · HDMI, channel 3'],
    ]);
  });

  it('puts speakers on the channel of their place, as a 7.1 output has them', () => {
    const labels: Record<string, string> = { SL: 'M+090', SR: 'M-090', RL: 'M+135', RR: 'M-135' };
    const layout = {
      speakers: speakers('FL', 'FR', 'C', 'LFE', 'SL', 'SR', 'RL', 'RR').map((s) => ({
        ...s,
        label: labels[s.id] ?? s.label ?? '',
      })),
    };
    expect(autoChannels(source({ layout }))).toEqual([0, 1, 2, 3, 6, 7, 4, 5]);
    // One that has no usual channel, and all go in the layout's order.
    layout.speakers.push({ ...speakers('TFL')[0], label: 'U+045' } as never);
    expect(autoChannels(source({ layout }))).toEqual([0, 1, 2, 3, 4, 5, 6, 7, null]);
  });

  it('has the surrounds before the centre on Linux, as wide as the output has speakers', () => {
    const wires = (channels: number, ...ids: string[]) => {
      const output = alsa(channels);
      return autoChannels(
        source({
          layout: { speakers: speakers(...ids) },
          sinks: [output],
          defaultSink: output.id,
          active: [],
        }),
      );
    };
    const five = ['FL', 'FR', 'C', 'LFE', 'SL', 'SR'];
    expect(wires(6, ...five)).toEqual([0, 1, 4, 5, 2, 3]);
    expect(wires(8, ...five)).toEqual([0, 1, 4, 5, 2, 3]);
    expect(wires(2, ...five)).toEqual([0, 1, null, null, null, null]);
    expect(wires(2, 'FL', 'FR')).toEqual([0, 1]);
  });

  it('says who has no channel left', () => {
    const active = [{ id: hdmi.id, channels: 2, master: true }];
    expect(wired(source({ active })).slice(1)).toEqual([
      ['FR', 'ok', null, 'This computer · HDMI, channel 2'],
      ['C', 'unwired', 'No channel left', 'This computer · HDMI'],
    ]);
  });

  it('says when a network speaker plays a mix instead', () => {
    const phone = sink('rtp:phone', 'network_speaker', 'Phone (network speaker)', 1);
    const listening = (mode: string) =>
      manual([route('FL', phone.id)], { sinks: [phone], listeners: [{ id: phone.id, mode }] });
    expect(wired(listening('binaural'))[0]).toEqual([
      'FL',
      'trouble',
      'Plays its own mix',
      'Audio Ninja speaker · Phone',
    ]);
    expect(wired(listening('channel:FL'))[0]?.[1]).toBe('ok');
  });

  it('has nowhere to play without an output', () => {
    expect(wired(source({ defaultSink: null }))[0]).toEqual(['FL', 'missing', 'No output', '']);
  });

  it('knows wired, missing, unconnected and silent speakers apart', () => {
    const away = sink('rtp:rear', 'network_speaker', 'rear (network speaker, not connected)', 1);
    const from = manual([route('FL', hdmi.id, 4, { trim_db: -1.5 })], {
      layout: { speakers: speakers('FL', 'FR', 'C', 'SL') },
      sinks: [hdmi, away],
      storedRoutes: [
        route('FL', hdmi.id, 4, { trim_db: -1.5, delay_ms: 3.1 }),
        route('FR', 'cpal:USB amp', 0),
        route('C', away.id, 0),
      ],
    });
    expect(wired(from)).toEqual([
      ['FL', 'ok', null, 'This computer · HDMI, channel 5'],
      ['FR', 'missing', 'Not found', 'USB amp'],
      ['C', 'trouble', 'Not connected', 'Audio Ninja speaker · rear'],
      ['SL', 'unwired', 'Not wired', ''],
    ]);
    expect(wiringOf(from).speakers[0]).toMatchObject({ trimDb: -1.5, delayMs: 3.1 });
  });
});

describe('changeRoutes', () => {
  it('writes an automatic wiring down before it changes one speaker', () => {
    const next = changeRoutes(source(), 'FR', { ...KEEP, sinkId: denPi.id, trimDb: -1 });
    expect(next).toEqual({
      routes: [
        route('FL', hdmi.id, 0),
        route('C', hdmi.id, 2),
        route('FR', denPi.id, 0, { trim_db: -1, delay_ms: 0 }),
      ],
      silenced: [],
      dropped: [],
    });
  });

  it('says whose sound is no longer shared out', () => {
    const laptop = sink('cpal:Laptop', 'local_device', 'Laptop', 2);
    const from = source({ sinks: [laptop, denPi], defaultSink: laptop.id });
    expect(changeRoutes(from, 'FL', { ...KEEP, sinkId: denPi.id }).silenced).toEqual(['C']);
  });

  it('keeps the others and room correction, and drops what the daemon would refuse', () => {
    const peq = [{ freq_hz: 60, gain_db: -4, q: 2 }];
    const from = manual([], {
      storedRoutes: [
        route('FL', hdmi.id, 0, { peq }),
        route('FR', 'cpal:gone', 0),
        route('C', hdmi.id, 2, { peq }),
      ],
    });
    const next = changeRoutes(from, 'FL', { ...KEEP, sinkId: denPi.id });
    expect(next.dropped).toEqual(['FR']);
    expect(next.routes).toEqual([
      route('C', hdmi.id, 2, { peq }),
      route('FL', denPi.id, 0, { peq }),
    ]);
  });

  it('silences a speaker', () => {
    const from = manual([route('FL', hdmi.id, 0)]);
    expect(changeRoutes(from, 'FL', { ...KEEP, sinkId: null }).routes).toEqual([]);
  });
});

it('describes how far behind a zone is', () => {
  expect([undefined, 0, 40, 200, 2100].map(describeDelay)).toEqual([
    null,
    null,
    '40 ms behind',
    '0.2 s behind',
    '2.1 s behind',
  ]);
});
