/** What the Health view reads from the daemon, for tests. */
import type { Schemas } from '../api/client';
import type { MockDaemon } from './mockDaemon';
import { hdmi } from './room';

export function openSink(
  id: string,
  part: Partial<Schemas['SinkStatus']> = {},
): Schemas['SinkStatus'] {
  return {
    id,
    channels: 8,
    sample_rate: 48_000,
    queued_frames: 0,
    underruns: 0,
    overruns: 0,
    device_errors: 0,
    master: id === hdmi.id,
    timeline_error_ms: 0.1,
    slipped_frames: 0,
    behind_ms: 0,
    device_latency_ms: 0,
    total_latency_ms: 21,
    latency: [],
    ...part,
  };
}

export const stats = (part: Partial<Schemas['DaemonStats']> = {}): Schemas['DaemonStats'] => ({
  cpu_percent: 4.2,
  memory_mb: 38.4,
  uptime_secs: 3 * 86_400,
  pid: 1,
  version: '0.1.0',
  ...part,
});

/** Answers the counters and the daemon's own numbers from `now`. */
export function mockHealth(daemon: MockDaemon) {
  const now = {
    active: [] as Schemas['SinkStatus'][],
    listeners: [] as (Schemas['Listener'] & { underruns: number; device_errors: number })[],
    stats: stats(),
  };
  daemon.on('GET /sinks/active', () => ({
    body: { active: now.active, listeners: now.listeners },
  }));
  daemon.on('GET /stats/daemon', () => ({ body: now.stats }));
  return now;
}
