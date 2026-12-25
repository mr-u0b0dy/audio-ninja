/** The line under the title: what the sound is and where it goes. */
import type { Schemas } from '../api';
import { layoutFormat } from '../room/geometry';
import type { Speaker } from '../room/geometry';

const CHANNELS: Record<number, string> = { 1: 'Mono', 2: 'Stereo' };

/** "Stereo → your 7.1.4 room. 44.1 kHz." Null when nothing is loaded. */
export function describeFormat(
  transport: Pick<Schemas['PlaybackStatus'], 'channels' | 'sample_rate'> | undefined,
  speakers: readonly Pick<Speaker, 'kind' | 'elevation'>[] | undefined,
  binaural: boolean,
): string | null {
  if (!transport || transport.channels < 1) return null;
  const { channels, sample_rate: rate } = transport;
  // A channel count alone doesn't say which channels they are: 8 can be 7.1 or 5.1.2.
  const what = CHANNELS[channels] ?? `${channels} channels`;
  const where = binaural
    ? ' → headphones, binaural'
    : speakers?.length
      ? ` → your ${layoutFormat(speakers)} room`
      : '';
  return `${what}${where}.${rate > 0 ? ` ${rate / 1000} kHz.` : ''}`;
}
