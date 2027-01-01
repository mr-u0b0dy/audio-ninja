import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { BatteryLevel } from '../../battery/BatteryLevel';
import { useBatteries } from '../../battery/useBatteries';
import { describeDelay, outputName, whyNotPlaying } from '../../room/wiring';
import type { ZoneDevice } from '../../room/wiring';
import type { Action } from './useAction';
import { useRead } from './useRead';

const readRenderers = (api: ApiClient) => api.get('/dlna');
const readCast = (api: ApiClient) => api.get('/cast');
const readStreams = (api: ApiClient) => api.get('/streams');

/** Outputs that play a stereo mix of everything, on or off, with how far behind each one is. */
export function Zones({ action }: { action: Action }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const sinks = useDaemonState((s) => s.sinkList?.sinks);
  const zones = useDaemonState((s) => s.zones?.zones);
  const warnings = useDaemonState((s) => s.zones?.warnings);
  const discovered = useDaemonState((s) => s.speakers?.discovered);
  const streamSettings = useDaemonState((s) => s.config?.stored?.config?.http_streams);
  const dlna = useRead(readRenderers, [zones, discovered]).data;
  const cast = useRead(readCast, [zones, discovered]).data;
  const streams = useRead(readStreams, [zones, streamSettings]).data;

  const batteries = useBatteries();

  if (!sinks || !zones) return null;
  // A network speaker that asks for the mix gets it without being a zone: see `Listeners`.
  const able = sinks.filter(
    (s) => s.capabilities.stereo_zone && (s.kind !== 'network_speaker' || zones.includes(s.id)),
  );
  const gone = zones.filter((id) => !able.some((s) => s.id === id));

  const devices: ZoneDevice[] = [...(dlna?.renderers ?? []), ...(cast?.devices ?? [])];
  const rows = [
    ...able.map((sink) => {
      const device = devices.find((d) => d.id === sink.id);
      const stream = streams?.streams?.find((s) => s.sink_id === sink.id);
      const { text, trouble } = outputName(sink);
      const [kind = '', ...name] = text.split(' · ');
      return {
        id: sink.id,
        name: stream?.name ?? device?.name ?? name.join(' · '),
        kind,
        delay: describeDelay(
          device?.latency_ms ?? stream?.latency_ms ?? sink.local?.expected_latency_ms,
        ),
        problem: whyNotPlaying(device) ?? trouble,
      };
    }),
    ...gone.map((id) => ({
      id,
      name: id.replace(/^[a-z]+:/, ''),
      kind: '',
      delay: null,
      problem: 'Not found',
    })),
  ];

  const set = (id: string, on: boolean) => {
    const next = on ? [...zones, id] : zones.filter((z) => z !== id);
    void action.run(on ? 'turn the zone on' : 'turn the zone off', async () => {
      await store.api.post('/zones', { body: { zones: next } });
      await store.refresh('zones');
    });
  };

  return (
    <section className="room-zones" aria-labelledby="room-zones">
      <h2 id="room-zones">Stereo zones</h2>
      <p className="room-hint">
        {rows.length
          ? 'These can only play stereo. They get a stereo mix of everything, a little behind the room.'
          : 'None found. Bluetooth speakers, and Google Cast and DLNA speakers on your network, Sonos included, show up here.'}
      </p>
      {rows.map(({ id, name, kind, delay, problem }) => (
        <label key={id} className="room-zone">
          <span className="room-zone__text">
            <span className="room-zone__name">{name}</span>
            <span className="room-zone__detail">
              {[kind, delay].filter(Boolean).join(' · ')}
              {problem ? (
                <>
                  {kind ? ' · ' : null}
                  <span className="room-problem">{problem}</span>
                </>
              ) : null}
              {batteries[id] ? ' · ' : null}
              <BatteryLevel battery={batteries[id]} />
            </span>
          </span>
          <input
            type="checkbox"
            aria-label={`${name} on`}
            checked={zones.includes(id)}
            disabled={!live || action.busy}
            onChange={(event) => {
              set(id, event.target.checked);
            }}
          />
        </label>
      ))}
      {warnings?.map((warning) => (
        <p key={warning} className="room-hint">
          {warning}
        </p>
      ))}
    </section>
  );
}
