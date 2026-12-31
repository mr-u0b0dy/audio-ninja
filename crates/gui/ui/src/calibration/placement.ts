/** Where the speakers stand, in the words the Calibrate view uses. No React. */
import type { Schemas } from '../api';
import { formatNumber, parseNumber } from '../views/room/words';

export type Placement = Schemas['Placement'];
export type MicPlace = Schemas['MicPlace'];
type SpeakerPlace = Schemas['SpeakerPlace'];
type LayoutSpeaker = Schemas['LayoutSpeaker'];

/** Where the microphone goes, in the middle of a sentence. */
export const PLACES: Readonly<Record<MicPlace, string>> = {
  seat: 'at your listening seat',
  right: '50 cm to the right of your seat',
  front: '50 cm in front of your seat',
  left: '50 cm to the left of your seat',
  back: '50 cm behind your seat',
};

/** A tape measure's reach: the daemon takes no other distances. */
const TAPE = { min: 0.2, max: 30 } as const;

/** "2.4", "2,4 m", or null for what can't be a distance. */
export function parseDistance(text: string): number | null {
  const metres = parseNumber(text, ' m');
  return metres !== null && metres >= TAPE.min && metres <= TAPE.max ? metres : null;
}

/** The places to measure from, in order; the seat only if the calibration doesn't count as it. */
export function placesToGo({ places }: Pick<Placement, 'places'>): MicPlace[] {
  return places.includes('seat') ? ['right', 'front'] : ['seat', 'right', 'front'];
}

/** What to use of what was found. */
export interface Use {
  distances: boolean;
  directions: boolean;
}

/** Whether there is anything to use for a speaker. */
export const isFound = (place: SpeakerPlace | undefined, use: Use): boolean =>
  (use.distances && (place?.distance_m ?? null) !== null) ||
  (use.directions && (place?.azimuth ?? null) !== null);

/** The layout's speaker, moved to where it was found. */
export function movedTo(speaker: LayoutSpeaker, place: SpeakerPlace, use: Use): LayoutSpeaker {
  return {
    ...speaker,
    distance: (use.distances ? place.distance_m : null) ?? speaker.distance,
    azimuth: (use.directions ? place.azimuth : null) ?? speaker.azimuth,
  };
}

/** "37° left", "straight ahead". */
export function describeAngle(azimuth: number): string {
  const side = Math.round(Math.abs(azimuth));
  if (side === 0) return 'straight ahead';
  if (side === 180) return 'straight behind';
  return `${side}° ${azimuth < 0 ? 'left' : 'right'}`;
}

export const describeDistance = (metres: number): string => `${formatNumber(metres, 2)} m`;
