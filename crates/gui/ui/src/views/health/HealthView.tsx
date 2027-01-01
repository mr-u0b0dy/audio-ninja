import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { useBatteries } from '../../battery/useBatteries';
import { EmptyState } from '../../components/EmptyState';
import { ErrorBanner } from '../../components/ErrorBanner';
import { View } from '../../components/View';
import { useLayout } from '../../shell/useLayout';
import type { WiringSource } from '../../room/wiring';
import { downloadJson } from '../room/download';
import { useAction } from '../room/useAction';
import { useRead } from '../room/useRead';
import { formatNumber } from '../room/words';
import { HealthList, HealthTable } from './HealthRows';
import {
  SYNC_TARGET_MS,
  describeUptime,
  healthRows,
  ms,
  notesOf,
  readCounters,
  summarize,
  totals,
} from './health';
import { makeReport } from './report';
import { usePolled } from './usePolled';
import './health.css';

/** The daemon counts its CPU time since the last answer, so the first one says nothing. */
const readDaemon = async (api: ApiClient) => {
  await api.get('/stats/daemon');
  await new Promise((done) => setTimeout(done, CPU_OVER_MS));
  return api.get('/stats/daemon');
};
const readRenderers = (api: ApiClient) => api.get('/dlna');
const readCast = (api: ApiClient) => api.get('/cast');
const readPlaying = (api: ApiClient) => api.get('/transport/playback-status');
const readStreams = (api: ApiClient) => api.get('/streams');

const COUNTERS_MS = 2_000;
const DAEMON_MS = 5_000;
const CPU_OVER_MS = 500;

export function HealthView() {
  const store = useDaemonStore();
  const phone = useLayout() === 'phone';
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const layout = useDaemonState((s) => s.layout);
  const speakers = useDaemonState((s) => s.speakers);
  const sinkList = useDaemonState((s) => s.sinkList);
  const sinksProblem = useDaemonState((s) => s.problems.sinkList);
  const sinks = useDaemonState((s) => s.sinks);
  const zones = useDaemonState((s) => s.zones?.zones);
  const transport = useDaemonState((s) => s.transport);
  const config = useDaemonState((s) => s.config);
  const batteries = useBatteries();
  const counters = usePolled(readCounters, COUNTERS_MS);
  const renderers = useRead(readRenderers, [zones, speakers?.discovered]).data;
  const cast = useRead(readCast, [zones, speakers?.discovered]).data;
  const streams = useRead(readStreams, [zones, config?.stored?.config?.http_streams]).data;
  const { problem, run, dismiss } = useAction();

  const failed = counters.data ? undefined : (counters.problem ?? sinksProblem);
  if (!counters.data || !sinkList || layout === undefined || !speakers) {
    return (
      <View title="Health">
        {failed ? (
          <EmptyState
            title="Can't show the outputs"
            action={
              <button
                type="button"
                className="button"
                onClick={() => {
                  void counters.reload();
                  void store.refresh('sinkList');
                }}
              >
                Try again
              </button>
            }
          >
            {failed.message}.
          </EmptyState>
        ) : null}
      </View>
    );
  }

  const playing = live && transport?.transport_state === 'Playing';
  const defaultSink = sinks?.default_sink ?? null;
  const wiring: WiringSource | null = layout?.speakers.length
    ? {
        layout,
        speakers,
        storedRoutes: config?.stored?.config?.routes,
        sinks: sinkList.sinks,
        defaultSink,
        active: counters.data.active,
        listeners: counters.data.listeners,
      }
    : null;
  const rows = healthRows({
    wiring,
    sinks: sinkList.sinks,
    defaultSink,
    counters: counters.data,
    zones: zones ?? [],
    renderers: [...(renderers?.renderers ?? []), ...(cast?.devices ?? [])],
    streams: streams?.streams ?? [],
    batteries,
    playing,
  });
  const { worstMs, dropouts } = totals(rows);
  const notes = notesOf(transport, config);

  return (
    <>
      {problem ? <ErrorBanner onDismiss={dismiss}>{problem}</ErrorBanner> : null}
      <View
        title="Health"
        actions={
          <button
            type="button"
            className="button"
            disabled={!live}
            onClick={() =>
              void run('save the report', async () => {
                downloadJson('audio-ninja-diagnostics.json', await makeReport(store));
              })
            }
          >
            Save a diagnostics report
          </button>
        }
      >
        <p className="health__summary">
          {live
            ? summarize(rows, playing, notes.length)
            : 'This is how it was when the daemon last answered.'}
        </p>
        {notes.length ? (
          <ul className="health__notes" aria-label="Problems">
            {notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        ) : null}
        <dl className="health__tiles">
          <Tile
            title="Worst sync error"
            value={worstMs === null ? null : ms(worstMs)}
            hint={
              worstMs === null
                ? 'Measured while something plays'
                : `Target under ${SYNC_TARGET_MS} ms`
            }
          />
          <Tile
            title="Dropouts"
            value={dropouts === null ? null : String(dropouts)}
            hint={
              dropouts === null
                ? 'Counted while something plays'
                : dropouts === 0
                  ? 'No output ran dry since it was opened'
                  : 'Times an output ran dry since it was opened'
            }
          />
          <DaemonTile />
          {transport?.live?.noise_reduction ? <NoiseTile /> : null}
        </dl>
        {rows.length === 0 ? (
          <EmptyState title="No outputs">
            The daemon found nothing to play on. Connect an output, or start a network speaker.
          </EmptyState>
        ) : phone ? (
          <HealthList rows={rows} />
        ) : (
          <HealthTable rows={rows} />
        )}
        {rows.some((r) => r.unreported) ? (
          <p className="health__hint">
            Network speakers keep time with the daemon’s clock by themselves. They don’t report how
            close they are, so no sync error is shown for them.
          </p>
        ) : null}
      </View>
    </>
  );
}

function Tile({ title, value, hint }: { title: string; value: string | null; hint: string }) {
  return (
    <div className="health__tile">
      <dt>{title}</dt>
      <dd className="health__value tabular">{value ?? '—'}</dd>
      <dd className="health__hint">{hint}</dd>
    </div>
  );
}

/** What taking noise out of the input that plays costs. */
function NoiseTile() {
  const live = usePolled(readPlaying, DAEMON_MS).data?.live;
  const noise = live?.noise_reduction;
  return (
    <Tile
      title="Noise reduction"
      value={noise ? `${formatNumber(noise.processor_percent, 1)}% CPU` : null}
      hint={noise ? `${live.device} · adds ${ms(noise.added_ms)}` : 'Measuring'}
    />
  );
}

/** The daemon answers zeros where the system doesn’t let it measure itself. */
function DaemonTile() {
  const { data } = usePolled(readDaemon, DAEMON_MS);
  if (!data) return <Tile title="Daemon" value={null} hint="Measuring" />;
  const up = `up ${describeUptime(data.uptime_secs)}`;
  if (data.memory_mb === 0) {
    return (
      <Tile title="Daemon" value={null} hint={`CPU use isn’t measured on this system · ${up}`} />
    );
  }
  return (
    <Tile
      title="Daemon"
      value={`${formatNumber(data.cpu_percent, data.cpu_percent < 10 ? 1 : 0)}% CPU`}
      hint={`${formatNumber(data.memory_mb, 0)} MB · ${up}`}
    />
  );
}
