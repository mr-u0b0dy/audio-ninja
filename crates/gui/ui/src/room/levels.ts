import { useState } from 'react';

import { useDaemonState, useMeters } from '../api';
import type { Schemas } from '../api';

export interface SpeakerLevel {
  /** RMS, dBFS. */
  db: number;
  /** Sound comes out of it, or did a moment ago. */
  playing: boolean;
}
export type SpeakerLevels = Readonly<Record<string, SpeakerLevel>>;

/** Quieter than this is silence: dither and reverb tails would keep a speaker lit. */
const HEARD_DB = -60;
/** Meter updates (10 a second) without sound before a speaker counts as quiet. */
const QUIET_AFTER = 10;

interface Heard {
  meters: Schemas['AudioLevels'] | undefined;
  levels: SpeakerLevels | undefined;
  /** Updates since each speaker was last heard. */
  since: Readonly<Record<string, number>>;
}
export const NOTHING_HEARD: Heard = { meters: undefined, levels: undefined, since: {} };

export function hear({ since }: Heard, meters: Schemas['AudioLevels'] | undefined): Heard {
  if (!meters) return NOTHING_HEARD;
  const levels: Record<string, SpeakerLevel> = {};
  const next: Record<string, number> = {};
  for (const { speaker_id: id, rms_db: db } of meters.speakers) {
    const silent = db >= HEARD_DB ? 0 : (since[id] ?? QUIET_AFTER) + 1;
    next[id] = silent;
    levels[id] = { db, playing: silent < QUIET_AFTER };
  }
  return { meters, levels, since: next };
}

/** Each speaker's level while something plays, a test tone included; undefined otherwise. */
export function useSpeakerLevels(): SpeakerLevels | undefined {
  const sounding = useDaemonState(
    (s) => s.transport?.transport_state === 'Playing' || Boolean(s.speakers?.test_tone),
  );
  const meters = useMeters(sounding);
  const [heard, setHeard] = useState(NOTHING_HEARD);
  if (heard.meters !== meters) setHeard(hear(heard, meters));
  return sounding ? heard.levels : undefined;
}
