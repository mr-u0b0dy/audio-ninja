import type { DaemonStore } from '../../api';
import { readCounters } from './health';

/**
 * What helps someone else find a problem: versions, the room, the outputs and their counters.
 * Without what is private: no code, address, setup file path, file names or music folders.
 */
export async function makeReport(store: DaemonStore) {
  const { api } = store;
  const [daemon, counters, sinks] = await Promise.all([
    api.get('/stats/daemon'),
    readCounters(api),
    api.get('/sinks'),
  ]);
  const { transport, config, layout, speakers, zones, receivers } = store.getState();
  return {
    made_at: new Date().toISOString(),
    daemon,
    playback: transport && {
      state: transport.transport_state,
      mode: transport.mode,
      sample_rate: transport.sample_rate,
      channels: transport.channels,
      underruns: transport.underruns,
      timeline_error_ms: transport.timeline_error_ms,
    },
    outputs: { ...counters, found: sinks.sinks, default_sink: sinks.default_sink },
    room: {
      layout: layout?.speakers,
      based_on: layout?.based_on,
      routing_mode: speakers?.routing_mode,
      routes: speakers?.routes,
      zones: zones?.zones,
    },
    processing: config?.processing,
    receivers: receivers?.receivers.map(({ id, enabled, state }) => ({ id, enabled, state })),
  };
}
