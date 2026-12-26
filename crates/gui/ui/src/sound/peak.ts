import { useState } from 'react';

import { useDaemonState, useMeters } from '../api';
import type { Schemas } from '../api';

/** Meter updates (10 a second) a peak stays up, so that it can be read. */
const HOLD = 10;
/** Quieter than this is silence. */
const SILENT_DB = -90;

interface Held {
  meters: Schemas['AudioLevels'] | undefined;
  recent: readonly number[];
}
const NOTHING: Held = { meters: undefined, recent: [] };

/** The loudest sample of an update, over every channel that leaves the engine. */
export function peakOf({
  channels,
  speakers,
}: Pick<Schemas['AudioLevels'], 'channels' | 'speakers'>) {
  return Math.max(-Infinity, ...[...channels, ...speakers].map((c) => c.peak_db));
}

export function hold({ recent }: Held, meters: Schemas['AudioLevels'] | undefined): Held {
  if (!meters) return NOTHING;
  return { meters, recent: [...recent, peakOf(meters)].slice(-HOLD) };
}

/** The peak of the last second in dBFS, `-Infinity` for silence; undefined while nothing plays. */
export function usePeak(): number | undefined {
  const playing = useDaemonState((s) => s.transport?.transport_state === 'Playing');
  const meters = useMeters(playing);
  const [held, setHeld] = useState(NOTHING);
  if (held.meters !== meters) setHeld(hold(held, meters));
  if (!playing || held.recent.length === 0) return undefined;
  const peak = Math.max(...held.recent);
  return peak < SILENT_DB ? -Infinity : peak;
}
