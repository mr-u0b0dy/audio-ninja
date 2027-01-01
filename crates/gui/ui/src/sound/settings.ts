/** The sound settings in the words the Sound view uses. No React. */
import type { Schemas } from '../api';

export type Processing = Schemas['ProcessingConfig'];
type Loudness = NonNullable<Processing['loudness']> | null;
export type Compression = NonNullable<Processing['drc']>;

/**
 * What the daemon starts with (`ProcessingConfig::default`), but for the volume, and for whose ears
 * headphones play for: that is about a person, not about the sound.
 */
export const DEFAULTS: Omit<Processing, 'volume_db' | 'ears'> = {
  loudness: null,
  drc: null,
  headroom_db: 3,
  binaural: false,
  spread: 'front',
};

export const isDefault = (processing: Processing): boolean =>
  lufsOf(processing.loudness) === null &&
  (processing.drc ?? null) === null &&
  processing.headroom_db === DEFAULTS.headroom_db &&
  processing.binaural === DEFAULTS.binaural &&
  processing.spread === DEFAULTS.spread;

const TARGETS = {
  television: -23,
  streaming_music: -14,
  film_theatrical: -27,
  film_home: -20,
} as const;

/** The loudness target as a number; null when loudness is left alone. */
export function lufsOf(loudness: Loudness | undefined): number | null {
  if (!loudness) return null;
  return typeof loudness === 'string' ? TARGETS[loudness] : loudness.custom.lufs;
}

/** The daemon's own name for a target where it has one, as the command line shows it. */
export function loudnessAt(lufs: number): Exclude<Loudness, null> {
  for (const [name, target] of Object.entries(TARGETS)) {
    if (target === lufs) return name as keyof typeof TARGETS;
  }
  return { custom: { lufs } };
}

export const COMPRESSION: Record<Compression, string> = {
  cinema: 'Cinema, 2:1',
  speech: 'Speech, 3:1',
  music: 'Music, 4:1',
};

export type ModeId = 'music' | 'movie' | 'night' | 'dialogue';
export interface Mode {
  id: ModeId;
  label: string;
  /** What it does to the sound; only what the engine really does. */
  text: string;
  sets: { loudness: Loudness; drc: Compression | null };
}

/** A mode is a pair of settings with a name: nothing else is kept about it. */
export const MODES: readonly Mode[] = [
  {
    id: 'music',
    label: 'Music',
    text: 'Music plays the mix as it was made: nothing is levelled or compressed.',
    sets: { loudness: null, drc: null },
  },
  {
    id: 'movie',
    label: 'Movie',
    text: 'Movie levels loudness between titles and gently tames peaks.',
    sets: { loudness: 'television', drc: 'cinema' },
  },
  {
    id: 'night',
    label: 'Night',
    text: 'Night brings quiet passages up and loud ones down, so the volume can stay low.',
    sets: { loudness: 'television', drc: 'music' },
  },
  {
    id: 'dialogue',
    label: 'Clear dialogue',
    text: 'Clear dialogue brings quiet speech up and holds loud effects back, in the whole mix.',
    sets: { loudness: 'television', drc: 'speech' },
  },
];

/** The mode these settings are, or null for a mix of your own. */
export function modeOf({ loudness, drc }: Pick<Processing, 'loudness' | 'drc'>): Mode | null {
  return (
    MODES.find(
      ({ sets }) => lufsOf(sets.loudness) === lufsOf(loudness) && sets.drc === (drc ?? null),
    ) ?? null
  );
}

/** "Delays, levels and EQ for 5 of 6 speakers"; null when no route changes the sound. */
export function describeCorrection(
  speakers: Pick<Schemas['SpeakersEvent'], 'layout_speakers' | 'routes'>,
): string | null {
  const routes = speakers.routes.filter((r) => speakers.layout_speakers.includes(r.speaker_id));
  const has = {
    delays: routes.filter((r) => r.delay_ms !== 0),
    levels: routes.filter((r) => r.trim_db !== 0),
    EQ: routes.filter((r) => r.peq?.length),
  };
  const kinds = Object.entries(has).filter(([, some]) => some.length > 0);
  if (kinds.length === 0) return null;
  const names = kinds.map(([kind]) => kind);
  const last = names.pop() ?? '';
  const what = names.length ? `${names.join(', ')} and ${last}` : last;
  const corrected = new Set(kinds.flatMap(([, some]) => some.map((r) => r.speaker_id))).size;
  const all = speakers.layout_speakers.length;
  const who = corrected === all ? `all ${all}` : `${corrected} of ${all}`;
  return `${what.charAt(0).toUpperCase()}${what.slice(1)} for ${who} speakers.`;
}

/** What the choices for `ears` are called. */
export function earsLabel(ears: Processing['ears'], about: Schemas['Ears'] | undefined): string {
  if (ears === 'model') return 'None, a simple model';
  if (ears === 'measured') return 'Measured on a dummy head';
  return `Your own: ${about?.own?.name || 'without a name'}`;
}

/** What to expect of the ears in use. */
export function describeEars(ears: Processing['ears'], about: Schemas['Ears'] | undefined): string {
  if (ears === 'model') return 'Left and right only: front, back and above sound alike.';
  const used = ears === 'own' ? about?.own : about?.measured;
  const heights = !used || used.highest - used.lowest > 20;
  const from = used ? ` Measured from ${String(used.directions)} directions.` : '';
  return heights
    ? `Front, back and above sound different, as with real ears.${from}`
    : `Front and back sound different. Heights weren’t measured, and play from ear height.${from}`;
}

type Mix = Schemas['IamfInfo']['mix_presentations'][number];

/** What the file calls a mix, in the reader's language where it has it. */
export function mixName({ id, names }: Mix, language: string): string {
  const [short = ''] = language.toLowerCase().split('-');
  const own =
    names.find((n) => n.language.toLowerCase() === language.toLowerCase()) ??
    names.find((n) => n.language.toLowerCase().startsWith(short)) ??
    names[0];
  return own?.name || `Mix ${id}`;
}
