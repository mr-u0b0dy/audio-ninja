/** Changes to a layout in the editor, before it is saved. Every function returns a new layout. */
import type { Schemas } from '../api';
import { layerOf, ringDistance } from './geometry';
import type { Layer } from './geometry';

export type LayoutSpeaker = Schemas['LayoutSpeaker'];
export interface LayoutDraft {
  name: string;
  based_on?: string | undefined;
  speakers: readonly LayoutSpeaker[];
}

/** From the daemon: `POST /layout` and `/layouts` take these numbers and no others. */
export const LIMITS = {
  speakers: 64,
  name: 64,
  azimuth: { min: -180, max: 180 },
  elevation: { min: -90, max: 90 },
  distance: { min: 0.1, max: 100 },
} as const;

/** A speaker's own fields: the role and the x, y, z follow from them, and the daemon works them out. */
function ownFields(speaker: LayoutSpeaker) {
  const { id, name, label, kind, azimuth, elevation, distance, max_spl_db, latency } = speaker;
  const own = { id, name, kind, azimuth, elevation, distance, max_spl_db, latency };
  return label === undefined ? own : { ...own, label };
}

export function toRequest({ name, based_on, speakers }: LayoutDraft): Schemas['LayoutRequest'] {
  return {
    name: name.trim(),
    ...(based_on === undefined ? {} : { based_on }),
    speakers: speakers.map(ownFields),
  };
}

/** A name still being typed counts as it is: "Desk " is on its way to "Desk two". */
export const sameLayout = (a: LayoutDraft, b: LayoutDraft): boolean =>
  a.name === b.name &&
  JSON.stringify(sorted(toRequest(a))) === JSON.stringify(sorted(toRequest(b)));

/** Fields in one order, so that only their values count. */
function sorted(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sorted);
  if (value === null || typeof value !== 'object') return value;
  return Object.fromEntries(
    Object.entries(value)
      .sort(([a], [b]) => (a < b ? -1 : 1))
      .map(([key, part]) => [key, sorted(part)]),
  );
}

export function changeSpeaker(
  draft: LayoutDraft,
  id: string,
  change: Partial<LayoutSpeaker>,
): LayoutDraft {
  return {
    ...draft,
    speakers: draft.speakers.map((s) => (s.id === id ? { ...s, ...change } : s)),
  };
}

export const removeSpeaker = (draft: LayoutDraft, id: string): LayoutDraft => ({
  ...draft,
  speakers: draft.speakers.filter((s) => s.id !== id),
});

export const NEW_NAME = 'New speaker';

/** A speaker in the widest gap at ear level, as far away as the others. */
export function addSpeaker(draft: LayoutDraft): { draft: LayoutDraft; id: string } {
  const { speakers } = draft;
  const ear = speakers.filter((s) => layerOf(s) === 'ear');
  const id = freeId(speakers, 'S1');
  const added: LayoutSpeaker = {
    id,
    name: NEW_NAME,
    kind: 'full_range',
    azimuth: widestGap(ear.map((s) => s.azimuth)),
    elevation: 0,
    distance: speakers.length ? ringDistance(speakers) : 2,
    max_spl_db: 110,
    latency: 0,
    role: id,
    position: {},
  };
  return { draft: { ...draft, speakers: [...speakers, added] }, id };
}

/** `wanted`, or with the first number that isn't taken: S1, S2, or SL-2. */
function freeId(speakers: readonly LayoutSpeaker[], wanted: string): string {
  const taken = new Set(speakers.map((s) => s.id));
  if (!taken.has(wanted)) return wanted;
  const stem = wanted === 'S1' ? 'S' : `${wanted}-`;
  let number = 2;
  while (taken.has(`${stem}${number}`)) number++;
  return `${stem}${number}`;
}

function widestGap(azimuths: readonly number[]): number {
  if (azimuths.length === 0) return 0;
  const angles = [...azimuths].sort((a, b) => a - b);
  let [from, width] = [0, 0];
  angles.forEach((angle, i) => {
    const next = angles[i + 1] ?? (angles[0] as number) + 360;
    if (next - angle > width) [from, width] = [angle, next - angle];
  });
  const middle = Math.round(from + width / 2);
  return middle > 180 ? middle - 360 : middle;
}

/** A standard place for a speaker, by its ITU-R BS.2051 label. */
export interface Position {
  label: string;
  /** What the presets call a speaker there. */
  id: string;
  name: string;
  kind: LayoutSpeaker['kind'];
  azimuth: number;
  elevation: number;
  layer: Layer;
}

/** Every labelled place in the presets, front to back, by layer. */
export function positionsIn(presets: readonly Schemas['LayoutPreset'][]): Position[] {
  const found = new Map<string, Position>();
  for (const { speakers } of presets) {
    for (const speaker of speakers) {
      const { label, id, name, kind, azimuth, elevation } = speaker;
      if (label === undefined || found.has(label)) continue;
      found.set(label, { label, id, name, kind, azimuth, elevation, layer: layerOf(speaker) });
    }
  }
  return [...found.values()].sort(
    (a, b) => Math.abs(a.azimuth) - Math.abs(b.azimuth) || a.azimuth - b.azimuth,
  );
}

/**
 * Give a speaker a standard place: it moves there. One that was `added` and isn't saved yet also
 * takes the usual id and, unless it has a name of its own, the usual name. Later the id stays,
 * because the wiring goes by it.
 */
export function takePosition(
  draft: LayoutDraft,
  speaker: LayoutSpeaker,
  position: Position | null,
  positions: readonly Position[],
  added: boolean,
): { draft: LayoutDraft; id: string } {
  if (!position) {
    const rest = { ...speaker };
    delete rest.label;
    const speakers = draft.speakers.map((s) => (s.id === speaker.id ? rest : s));
    return { draft: { ...draft, speakers }, id: speaker.id };
  }
  const { label, kind, azimuth, elevation } = position;
  const usual = positions.find((p) => p.label === speaker.label)?.name ?? NEW_NAME;
  const others = draft.speakers.filter((s) => s.id !== speaker.id);
  const id = added ? freeId(others, position.id) : speaker.id;
  const name = speaker.name === usual ? position.name : speaker.name;
  return {
    draft: changeSpeaker(draft, speaker.id, { id, name, label, kind, azimuth, elevation }),
    id,
  };
}

/** Why the daemon would refuse it, or null. */
export function problemOf({ name, speakers }: LayoutDraft): string | null {
  if (!name.trim()) return 'Give the layout a name.';
  if (speakers.length === 0) return 'A layout needs at least one speaker.';
  const nameless = speakers.find((s) => !s.name.trim());
  return nameless ? `Give speaker ${nameless.id} a name.` : null;
}
