import { describe, expect, it } from 'vitest';

import type { Schemas } from '../../api';
import type { WiringSource } from '../../room/wiring';
import { bluetooth, hdmi, sink, speakers } from '../../test/room';
import { openSink } from '../../test/health';
import { describeUptime, healthRows, ms, notesOf, summarize, totals } from './health';
import type { HealthSource } from './health';

const den = sink('snapcast:den', 'snapcast', 'den-pi (Snapcast)', 1);
const kitchen = sink('dlna:kitchen', 'dlna', 'Kitchen (DLNA, stereo zone)', 2);

function route(speaker_id: string, sink_id: string, channel = 0): Schemas['Route'] {
  return { speaker_id, sink_id, channel, trim_db: 0, delay_ms: 0 };
}

function source(
  { routes = [], ...part }: Partial<HealthSource> & { routes?: Schemas['Route'][] } = {},
  ids = ['FL', 'FR', 'SL'],
): HealthSource {
  const sinks = part.sinks ?? [hdmi, den, kitchen];
  const wiring: WiringSource = {
    layout: { speakers: speakers(...ids) },
    speakers: { routing_mode: routes.length ? 'manual' : 'auto', routes },
    storedRoutes: routes,
    sinks,
    defaultSink: hdmi.id,
    active: [],
  };
  return {
    wiring,
    sinks,
    defaultSink: hdmi.id,
    counters: { active: [], listeners: [] },
    zones: [],
    renderers: [],
    streams: [],
    batteries: {},
    playing: true,
    ...part,
  };
}

describe('the rows', () => {
  it('show the live drift of a Bluetooth speaker, and what it costs', () => {
    const jbl = bluetooth('cpal:JBL', 'JBL Flip', true);
    const patio = bluetooth('cpal:Patio', 'Patio');
    const at = (timeline_error_ms: number) =>
      healthRows(
        source({
          sinks: [hdmi, jbl, patio],
          routes: [route('FL', hdmi.id), route('FR', hdmi.id, 1), route('SL', jbl.id)],
          zones: [patio.id],
          counters: {
            active: [
              openSink(hdmi.id),
              openSink(jbl.id, { timeline_error_ms, slipped_frames: 40 }),
              openSink(patio.id, { behind_ms: 180 }),
            ],
            added_delay_ms: 200,
            listeners: [],
          },
        }),
      );
    const [wired, one, zone] = at(1.2);
    expect(wired?.details.some((d) => d.value.includes('for it'))).toBe(false);
    expect(one).toMatchObject({
      output: 'Bluetooth · JBL Flip',
      plays: 'SL',
      syncMs: 1.2,
      status: 'In sync, as far as it reports',
    });
    expect(one?.details).toContainEqual({ label: 'Everything else', value: 'waits 200 ms for it' });
    expect(zone).toMatchObject({ plays: 'Stereo zone', latency: '0.2 s behind', tone: 'zone' });
    expect(at(12)[1]).toMatchObject({ status: 'Out of sync, 12 ms late', trouble: 'sync' });
  });

  it('put the speakers of an output together', () => {
    const rows = healthRows(
      source({
        routes: [route('FL', hdmi.id), route('FR', hdmi.id, 1), route('SL', den.id)],
        counters: {
          active: [
            openSink(hdmi.id, { total_latency_ms: 21, timeline_error_ms: 0.1 }),
            openSink(den.id, { total_latency_ms: 120, timeline_error_ms: -0.8, underruns: 2 }),
          ],
          listeners: [],
        },
      }),
    );
    expect(rows).toMatchObject([
      {
        output: 'This computer · HDMI',
        plays: 'FL, FR',
        latency: '21 ms',
        syncMs: 0.1,
        dropouts: 0,
        status: 'In sync',
        tone: 'ok',
      },
      // Its number would only say that the daemon sends on time.
      { output: 'Snapcast · den-pi', plays: 'SL', syncMs: null, dropouts: 2, status: 'Playing' },
    ]);
    expect(summarize(rows, true)).toBe('Nothing needs attention.');
    expect(summarize(rows.slice(0, 1), true)).toBe('Everything is in sync.');
    expect(totals(rows)).toEqual({ worstMs: 0.1, dropouts: 2 });
  });

  it('have no numbers while nothing is open or playing', () => {
    const idle = healthRows(source({ playing: false }));
    expect(idle).toMatchObject([
      { plays: 'FL, FR, SL', latency: null, syncMs: null, dropouts: null, status: 'Ready' },
    ]);
    expect(totals(idle)).toEqual({ worstMs: null, dropouts: null });
    expect(summarize(idle, false)).toBe(
      'Nothing needs attention. Sync is measured while something plays.',
    );
    // Paused: the error is from before.
    const counters = { active: [openSink(hdmi.id, { timeline_error_ms: 9 })], listeners: [] };
    expect(healthRows(source({ playing: false, counters }))).toMatchObject([
      { syncMs: null, status: 'Ready' },
    ]);
  });

  it('say how far an output is off, and which way', () => {
    const counters = { active: [openSink(hdmi.id, { timeline_error_ms: 12.4 })], listeners: [] };
    const rows = healthRows(source({ counters }));
    expect(rows).toMatchObject([{ status: 'Out of sync, 12 ms late', tone: 'attention' }]);
    expect(summarize(rows, true)).toBe(
      'One output needs attention: This computer · HDMI is out of sync.',
    );
  });

  it('say what is missing, away or not wired', () => {
    const away = sink('snapcast:den', 'snapcast', 'den-pi (Snapcast, not connected)', 1);
    const rows = healthRows(
      source({
        sinks: [hdmi, away],
        routes: [route('FL', 'rtp:gone'), route('FR', den.id)],
        // The daemon goes on sending to where a speaker was.
        counters: { active: [openSink('rtp:gone')], listeners: [] },
      }),
    );
    expect(rows).toMatchObject([
      { output: 'gone', plays: 'FL', status: 'Not found', latency: null, dropouts: null },
      { output: 'Snapcast · den-pi', status: 'Not connected', trouble: 'away', fix: true },
      { output: 'Not wired', plays: 'SL', status: 'Silent', trouble: 'silent', fix: true },
    ]);
    expect(summarize(rows, true)).toBe(
      'Three things need attention: one isn’t found, one isn’t connected, some speakers have no output.',
    );
  });

  it('say so when the default output is gone', () => {
    expect(healthRows(source({ sinks: [den] }))).toMatchObject([
      { output: 'HDMI', status: 'Not found', trouble: 'missing' },
    ]);
    const nothing = source({ sinks: [], defaultSink: null });
    if (nothing.wiring) nothing.wiring.defaultSink = null;
    expect(healthRows(nothing)).toMatchObject([{ status: 'No output found', tone: 'attention' }]);
  });

  it('keep stereo zones out of the sync numbers', () => {
    const rows = healthRows(
      source({
        zones: [kitchen.id, 'http:gone'],
        renderers: [{ id: kitchen.id, latency_ms: 1800 }],
        counters: { active: [openSink(kitchen.id, { timeline_error_ms: 40 })], listeners: [] },
      }),
    );
    expect(rows.slice(1)).toMatchObject([
      {
        output: 'DLNA · Kitchen',
        plays: 'Stereo zone',
        latency: '1.8 s behind',
        syncMs: null,
        status: 'Stereo zone, looser sync',
        tone: 'zone',
      },
      { output: 'gone', status: 'Not found', trouble: 'missing' },
    ]);
  });

  it('give the reason a zone does not play', () => {
    const renderers = [{ id: kitchen.id, state: 'error' as const, last_error: 'It refused FLAC' }];
    expect(healthRows(source({ zones: [kitchen.id], renderers }))[1]).toMatchObject({
      status: 'It refused FLAC',
      trouble: 'other',
    });
    const taken = [{ id: kitchen.id, state: 'taken_over' as const }];
    expect(healthRows(source({ zones: [kitchen.id], renderers: taken }))[1]?.status).toMatch(
      /Something else plays on it/,
    );
  });

  it('list the headphones that ask for a mix', () => {
    const listener = {
      id: 'rtp:phone',
      name: 'Phone',
      mode: 'binaural',
      facing: 0,
      problem: null,
      underruns: 1,
      device_errors: 0,
    };
    const rows = healthRows(source({ counters: { active: [], listeners: [listener] } }));
    expect(rows[1]).toMatchObject({
      output: 'Phone',
      plays: 'Headphone mix',
      dropouts: 1,
      status: 'Connected',
    });
  });

  it('show the default output before there is a layout', () => {
    expect(healthRows(source({ wiring: null }))).toMatchObject([
      { output: 'This computer · HDMI', plays: 'Everything, without a layout' },
    ]);
  });

  it('keep the technical numbers apart', () => {
    const counters = {
      active: [
        openSink(hdmi.id, {
          slipped_frames: -12,
          latency: [
            { name: 'block', ms: 10.7 },
            { name: 'queue', ms: 4 },
          ],
        }),
      ],
      listeners: [],
    };
    expect(healthRows(source({ counters }))[0]?.details).toEqual([
      { label: 'Latency', value: 'mixing 11 ms, waiting 4.0 ms' },
      { label: 'Format', value: '48 kHz, 8 channels' },
      { label: 'Clock drift', value: '12 samples repeated to stay in time' },
      { label: 'Samples dropped', value: '0' },
      { label: 'Device errors', value: '0' },
    ]);
  });
});

it('writes times as people do', () => {
  expect([ms(0.04), ms(1.24), ms(120.4)]).toEqual(['0.0 ms', '1.2 ms', '120 ms']);
  expect([30, 60, 7300, 3 * 86_400 + 5].map(describeUptime)).toEqual([
    'less than a minute',
    '1 minute',
    '2 hours',
    '3 days',
  ]);
});

it('notes the problems that belong to no output', () => {
  const transport = { last_error: 'the disk is gone' } as Schemas['PlaybackStatus'];
  const config = { stored: { warnings: ['unknown key "x"'] } } as unknown as Schemas['ConfigEvent'];
  expect(notesOf(transport, config)).toEqual([
    'The last problem: the disk is gone.',
    'Setup file: unknown key "x"',
  ]);
  expect(notesOf(undefined, undefined)).toEqual([]);
});
