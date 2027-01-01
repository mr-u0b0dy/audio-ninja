import { useDaemonState } from '../api';
import type { Schemas } from '../api';
import { useWiringSource } from '../room/useWiringSource';
import { wiringOf } from '../room/wiring';
import { bySpeaker } from './battery';
import type { Batteries } from './battery';

const NONE: Batteries = {};

/** By output. An older daemon knows of none. */
export const useBatteries = (): Batteries => useDaemonState((s) => s.sinks?.batteries) ?? NONE;

/** By speaker of the layout. */
export function useSpeakerBatteries(layout: Pick<Schemas['SpeakerLayout'], 'speakers'>) {
  const batteries = useBatteries();
  const source = useWiringSource(layout);
  if (!source || batteries === NONE) return NONE;
  return bySpeaker(source, wiringOf(source), batteries);
}
