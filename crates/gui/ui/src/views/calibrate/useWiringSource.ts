import { useDaemonState } from '../../api';
import type { Schemas } from '../../api';
import type { WiringSource } from '../../room/wiring';

/** What `room/wiring.ts` needs; null until the daemon has sent it. */
export function useWiringSource(layout: Pick<Schemas['SpeakerLayout'], 'speakers'>) {
  const speakers = useDaemonState((s) => s.speakers);
  const sinks = useDaemonState((s) => s.sinkList?.sinks);
  const live = useDaemonState((s) => s.sinks);
  const storedRoutes = useDaemonState((s) => s.config?.stored?.config?.routes);
  if (!speakers || !sinks || !live) return null;
  const source: WiringSource = {
    layout,
    speakers,
    storedRoutes,
    sinks,
    defaultSink: live.default_sink ?? null,
    active: live.active,
    listeners: live.listeners,
  };
  return source;
}
