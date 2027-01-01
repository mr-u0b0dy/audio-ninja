/** What is done about a hum at the seat, in words. No React. */
import type { Schemas } from '../../api';
import { formatNumber } from '../room/words';

type Status = Schemas['AntiNoise']['status'];

/** What it does now. */
export function humOf({ state, problem, speakers }: Status): string {
  switch (state) {
    case 'off':
      return 'Off';
    case 'paused':
      return `Paused: ${problem ?? 'not now'}`;
    case 'listening':
      return 'Listening for a steady hum';
    case 'measuring':
      return 'Playing the hum softly, to hear how the speakers arrive';
    case 'cancelling':
      return `Playing its opposite on ${speakers.join(', ')}`;
    case 'resting':
      return 'Waiting before it tries again';
    case 'gave_up':
      return 'Silent: it didn’t work three times';
    case 'unavailable':
      return `It can’t work now: ${problem ?? 'nobody knows why'}`;
  }
}

/** The hums it has found, and how much quieter they are. */
export function tonesOf({ state, tones }: Status): string {
  if (tones.length === 0) return '—';
  const word = ({ hz, quieter_db: db }: Status['tones'][number]) => {
    const pitch = `${formatNumber(hz, 0)} Hz`;
    if (state !== 'cancelling') return pitch;
    return db < 0.5 ? `${pitch} as loud as before` : `${pitch} ${formatNumber(db, 0)} dB quieter`;
  };
  return tones.map(word).join(', ');
}
