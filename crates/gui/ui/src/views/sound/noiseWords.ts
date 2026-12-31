/** What the room's microphone hears, in words. No React. */
import type { Schemas } from '../../api';
import { formatNumber } from '../room/words';

type Status = Schemas['RoomNoise']['status'];

/** A room is never quite the same: the daemon takes less than this for none. */
const NO_RISE_DB = 3;
/** Music this far above the noise is easy to hear, and hides how loud the noise really is. */
const CLEAR_DB = 12;

export function noiseOf(status: Status): string {
  const { state, noise_risen_db: risen, music_above_noise_db: above } = status;
  if (state === 'waiting') return 'Not listening: nothing plays';
  if (state === 'learning') return 'Learning how the room sounds…';
  if (state !== 'listening' || risen === null) return '—';
  if (risen < NO_RISE_DB) return 'As quiet as it gets';
  if (above !== null && above >= CLEAR_DB) return 'Too quiet to matter';
  return `${formatNumber(risen, 0)} dB above the quietest`;
}

export function boostOf({ boost_db: boost, at_full_volume: full }: Status): string {
  const louder = boost < 0.1 ? 'As loud as the volume says' : `${formatNumber(boost, 1)} dB louder`;
  return full ? `${louder}: the volume is all the way up` : louder;
}

/** The inputs that can hear the room, and the chosen one even if it is unplugged. */
export function microphones(
  inputs: readonly Schemas['InputDeviceInfo'][],
  chosen: string,
): string[] {
  const names = inputs
    .filter((d) => d.available && !['loopback', 'monitor'].includes(d.device_type))
    .map((d) => d.name);
  return chosen && !names.includes(chosen) ? [...names, chosen] : names;
}
