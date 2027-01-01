/**
 * What the Health view says: a row for each output in use, and one line about them all. Only what
 * was measured gets a number; for the rest `null`, which the view shows as "—".
 */
import type { Answer, ApiClient, DaemonState, Schemas } from '../../api';
import { isLow } from '../../battery/battery';
import type { Batteries, Battery } from '../../battery/battery';
import { describeDelay, isMix, outputName, whyNotPlaying, wiringOf } from '../../room/wiring';
import type { WiredSpeaker, WiringSource, ZoneDevice } from '../../room/wiring';
import { formatNumber } from '../room/words';

/** Outputs this close to the shared clock play as one. */
export const SYNC_TARGET_MS = 5;

export const readCounters = (api: ApiClient) => api.get('/sinks/active');
export type Counters = Answer<'/sinks/active', 'get'>;
type OpenSink = Counters['active'][number];

/** What is wrong with an output, for the summary to count. */
export type Trouble = 'missing' | 'away' | 'sync' | 'silent' | 'battery' | 'other';

export interface HealthRow {
  key: string;
  output: string;
  /** "FL, FR", "Stereo zone", "Headphone mix". */
  plays: string;
  /** "120 ms", "1.8 s behind". */
  latency: string | null;
  /** How far it is from the shared clock, without a sign. */
  syncMs: number | null;
  dropouts: number | null;
  /** Only where it reports one. */
  battery?: Battery;
  /** It keeps time by itself and doesn't say how well. */
  unreported?: boolean;
  /** In words: "In sync", "Not found". */
  status: string;
  tone: 'ok' | 'quiet' | 'zone' | 'attention';
  trouble: Trouble | null;
  /** The wiring in Room can help. */
  fix: boolean;
  /** For who wants them: buffers, clock drift, errors. */
  details: readonly { label: string; value: string }[];
}

export interface HealthSource {
  /** Null until a layout is chosen. */
  wiring: WiringSource | null;
  sinks: readonly Schemas['SinkInfo'][];
  defaultSink: string | null;
  counters: Counters;
  zones: readonly string[];
  /** DLNA renderers and Google Cast devices. */
  renderers: readonly ZoneDevice[];
  streams: readonly Pick<Schemas['HttpStream'], 'sink_id' | 'name' | 'latency_ms'>[];
  batteries: Batteries;
  playing: boolean;
}

/**
 * Outputs whose clock the daemon hears back from. Network speakers follow its clock by themselves
 * and don't report how well: for them its number only says that it sends on time.
 */
const MEASURED: readonly Schemas['SinkInfo']['kind'][] = ['local_device', 'null'];

/** Before the id in the key of a speaker that asks for what it hears. */
const LISTENER = 'listener ';

/** `cpal:HDMI 1` without its prefix. */
const plainId = (id: string) => id.replace(/^[a-z0-9]+:/, '') || id;

export function healthRows(source: HealthSource): HealthRow[] {
  return rowsOf(source).map((row) => {
    const battery = source.batteries[row.key.replace(LISTENER, '')];
    if (!battery) return row;
    // What keeps it from playing now is worse than what will.
    if (!isLow(battery) || row.trouble) return { ...row, battery };
    return { ...row, battery, trouble: 'battery' };
  });
}

function rowsOf(source: HealthSource): HealthRow[] {
  const { wiring, sinks, defaultSink, counters, zones, playing } = source;
  const open = (id: string) => counters.active.find((s) => s.id === id);
  const nameOf = (id: string) => {
    const sink = sinks.find((s) => s.id === id);
    return sink ? outputName(sink).text : plainId(id);
  };
  const rows: HealthRow[] = [];

  /** An output of the room: in time with the others, to the sample. */
  const room = (
    id: string,
    plays: string,
    bad?: Pick<WiredSpeaker, 'state' | 'problem'>,
  ): HealthRow => {
    const sink = open(id);
    const known = sinks.find((s) => s.id === id);
    const kind = known?.kind;
    const bluetooth = known?.local?.bluetooth ?? false;
    const base = {
      key: id,
      output: nameOf(id),
      plays,
      latency: sink ? ms(sink.total_latency_ms) : null,
      syncMs: kind && MEASURED.includes(kind) ? errorOf(sink, playing) : null,
      dropouts: sink?.underruns ?? null,
      unreported: kind !== undefined && !MEASURED.includes(kind),
      details: [
        ...detailsOf(sink),
        ...(bluetooth && counters.added_delay_ms
          ? [{ label: 'Everything else', value: `waits ${ms(counters.added_delay_ms)} for it` }]
          : []),
      ],
      fix: false,
      trouble: null,
    };
    if (bad?.problem) {
      const trouble = bad.state === 'missing' ? 'missing' : awayOrOther(bad.problem);
      return {
        ...none(id, base.output, plays),
        status: trouble === 'missing' ? 'Not found' : bad.problem,
        trouble,
      };
    }
    if (base.syncMs === null) {
      return { ...base, status: sink && playing ? 'Playing' : 'Ready', tone: 'quiet' } as const;
    }
    if (base.syncMs < SYNC_TARGET_MS) {
      // The radio link behind a Bluetooth output says nothing about itself.
      const status = bluetooth ? 'In sync, as far as it reports' : 'In sync';
      return { ...base, status, tone: 'ok' } as const;
    }
    const way = (sink?.timeline_error_ms ?? 0) > 0 ? 'late' : 'early';
    return {
      ...base,
      status: `Out of sync, ${ms(base.syncMs)} ${way}`,
      tone: 'attention',
      trouble: 'sync',
    } as const;
  };

  if (!wiring) {
    if (defaultSink !== null) rows.push(room(defaultSink, 'Everything, without a layout'));
  } else {
    const { mode, speakers } = wiringOf(wiring);
    const sinkOf = (s: WiredSpeaker) => (mode === 'auto' ? defaultSink : s.route?.sink_id);
    // Wired automatically, what a speaker without a channel should play goes to the others.
    const placed = speakers.filter((s) => s.state !== 'unwired');
    for (const id of new Set(placed.map(sinkOf))) {
      const on = placed.filter((s) => sinkOf(s) === id);
      const bad = on.find((s) => s.problem);
      const plays = on.map((s) => s.id).join(', ');
      if (id === null || id === undefined) {
        rows.push({ ...none('none', 'No output', plays), status: 'No output found' });
      } else rows.push(room(id, plays, bad));
    }
    const silent = speakers.filter((s) => s.state === 'unwired');
    if (mode === 'manual' && silent.length) {
      rows.push({
        ...none('unwired', 'Not wired', silent.map((s) => s.id).join(', ')),
        status: 'Silent',
        trouble: 'silent',
      });
    }
  }

  for (const id of zones) {
    const sink = sinks.find((s) => s.id === id);
    const renderer = source.renderers.find((r) => r.id === id);
    const stream = source.streams.find((s) => s.sink_id === id);
    const problem = !sink
      ? 'Not found'
      : (whyNotPlaying(renderer) ?? sentence(outputName(sink).trouble));
    rows.push({
      key: id,
      output: nameOf(id),
      plays: 'Stereo zone',
      latency: describeDelay(
        renderer?.latency_ms ?? stream?.latency_ms ?? sink?.local?.expected_latency_ms,
      ),
      syncMs: null,
      dropouts: problem ? null : (open(id)?.underruns ?? null),
      status: problem ?? 'Stereo zone, looser sync',
      tone: problem ? 'attention' : 'zone',
      trouble: !problem ? null : sink ? awayOrOther(problem) : 'missing',
      fix: problem !== null,
      details: problem ? [] : detailsOf(open(id)),
    });
  }

  for (const listener of counters.listeners) {
    const { mode, problem } = listener;
    rows.push({
      key: LISTENER + listener.id,
      output: listener.name || plainId(listener.id),
      plays: !isMix(mode)
        ? mode.replace(/^channel:/, '')
        : mode === 'binaural'
          ? 'Headphone mix'
          : 'Stereo mix',
      latency: null,
      syncMs: null,
      dropouts: listener.underruns,
      status: problem ? (sentence(problem) ?? '') : 'Connected',
      tone: problem ? 'attention' : 'quiet',
      trouble: problem ? 'other' : null,
      fix: false,
      details: listener.device_errors
        ? [{ label: 'Device errors', value: String(listener.device_errors) }]
        : [],
    });
  }
  return rows;
}

const none = (key: string, output: string, plays: string) =>
  ({
    key,
    output,
    plays,
    latency: null,
    syncMs: null,
    dropouts: null,
    status: '',
    tone: 'attention',
    trouble: 'missing',
    fix: true,
    details: [],
  }) satisfies HealthRow;

const awayOrOther = (problem: string): Trouble =>
  /not (connected|found|answering)|offline|away/i.test(problem) ? 'away' : 'other';

const sentence = (text: string | null) =>
  text === null ? null : text.charAt(0).toUpperCase() + text.slice(1);

/** What it was when playback stopped says nothing about now. */
const errorOf = (sink: OpenSink | undefined, playing: boolean) =>
  playing && typeof sink?.timeline_error_ms === 'number' ? Math.abs(sink.timeline_error_ms) : null;

/** "0.4 ms", "120 ms". */
export function ms(value: number): string {
  return `${formatNumber(value, value < 10 ? 1 : 0)} ms`;
}

const STAGES: Record<string, string> = {
  block: 'mixing',
  queue: 'waiting',
  wait: 'waiting for Bluetooth',
  device: 'the device',
};

function detailsOf(sink: OpenSink | undefined): HealthRow['details'] {
  if (!sink) return [];
  const { slipped_frames: slipped } = sink;
  return [
    {
      label: 'Latency',
      value: sink.latency.map((s) => `${STAGES[s.name] ?? s.name} ${ms(s.ms)}`).join(', '),
    },
    { label: 'Format', value: `${sink.sample_rate / 1000} kHz, ${sink.channels} channels` },
    {
      label: 'Clock drift',
      value: slipped
        ? `${Math.abs(slipped)} samples ${slipped > 0 ? 'skipped' : 'repeated'} to stay in time`
        : 'None to correct',
    },
    { label: 'Samples dropped', value: String(sink.overruns) },
    { label: 'Device errors', value: String(sink.device_errors) },
  ];
}

const NUMBERS = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine'];
const word = (n: number) => NUMBERS[n] ?? String(n);

const TROUBLES: Record<Trouble, (n: number) => string> = {
  missing: (n) => (n === 1 ? 'isn’t found' : 'aren’t found'),
  away: (n) => (n === 1 ? 'isn’t connected' : 'aren’t connected'),
  sync: (n) => (n === 1 ? 'is out of sync' : 'are out of sync'),
  silent: (n) => (n === 1 ? 'has speakers without an output' : 'have speakers without an output'),
  battery: (n) => (n === 1 ? 'is low on battery' : 'are low on battery'),
  other: (n) => (n === 1 ? 'reports a problem' : 'report a problem'),
};

/** "Two things need attention: one isn’t found, one is out of sync." `notes`: how many follow it. */
export function summarize(rows: readonly HealthRow[], playing: boolean, notes = 0): string {
  const bad = rows.flatMap((r) => (r.trouble ? [r.trouble] : []));
  if (bad.length === 0) {
    if (notes) return 'The outputs are fine, but something went wrong:';
    if (!playing) return 'Nothing needs attention. Sync is measured while something plays.';
    return rows.some((r) => r.syncMs !== null) && !rows.some((r) => r.unreported)
      ? 'Everything is in sync.'
      : 'Nothing needs attention.';
  }
  const kinds = (Object.keys(TROUBLES) as Trouble[]).flatMap((kind) => {
    const n = bad.filter((t) => t === kind).length;
    return n ? [{ kind, n }] : [];
  });
  const [only] = kinds;
  if (bad.length === 1 && only) {
    const row = rows.find((r) => r.trouble);
    if (only.kind === 'silent') return `Some speakers have no output: ${row?.plays}.`;
    return `One output needs attention: ${row?.output} ${TROUBLES[only.kind](1)}.`;
  }
  const parts = kinds.map(({ kind, n }) =>
    kind === 'silent'
      ? 'some speakers have no output'
      : `${word(n).toLowerCase()} ${TROUBLES[kind](n)}`,
  );
  return `${word(bad.length)} things need attention: ${parts.join(', ')}.`;
}

/** The largest error of the room's outputs, and the dropouts of all of them. */
export function totals(rows: readonly HealthRow[]) {
  const errors = rows.flatMap((r) => (r.syncMs === null ? [] : [r.syncMs]));
  const gaps = rows.flatMap((r) => (r.dropouts === null ? [] : [r.dropouts]));
  return {
    worstMs: errors.length ? Math.max(...errors) : null,
    dropouts: gaps.length ? gaps.reduce((sum, n) => sum + n, 0) : null,
  };
}

/** "3 days", "2 hours", "5 minutes". */
export function describeUptime(seconds: number): string {
  for (const [unit, length] of [
    ['day', 86_400],
    ['hour', 3600],
    ['minute', 60],
  ] as const) {
    const n = Math.floor(seconds / length);
    if (n > 0) return `${n} ${unit}${n === 1 ? '' : 's'}`;
  }
  return 'less than a minute';
}

/** Problems that belong to no output: playback's last error, the setup file's warnings. */
export function notesOf(
  transport: DaemonState['transport'],
  config: DaemonState['config'],
): string[] {
  return [
    ...(transport?.last_error ? [`The last problem: ${transport.last_error}.`] : []),
    ...(config?.stored?.warnings ?? []).map((w) => `Setup file: ${w}`),
  ];
}
