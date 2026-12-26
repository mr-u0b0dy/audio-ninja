/**
 * Where things go on the room plan. The plan looks down on the room: ahead is up, right is
 * right, and azimuth is positive to the right, as in the layout. Units are the drawing's own.
 *
 * Ear-level speakers are to scale: the farthest one is on the outer ring. The other layers are
 * not. Speakers at 30 degrees of elevation would sit almost on the ear-level ones, so height
 * speakers get a ring of their own inside it, and low speakers and subs go outside it.
 */
import type { Schemas } from '../api';

export type Speaker = Pick<
  Schemas['LayoutSpeaker'],
  'id' | 'name' | 'kind' | 'azimuth' | 'elevation' | 'distance'
>;
export type Layer = 'ear' | 'height' | 'low' | 'sub';

/** A place in the room, in metres from the main seat: `x` to the right, `y` ahead. */
export interface Spot {
  x: number;
  y: number;
}
/** A place on the drawing: `y` grows downwards. */
export interface Point {
  x: number;
  y: number;
}

/** Radius of the ear-level ring. */
export const RING = 170;
export const HEIGHT_RING = 90;
const LAYER_RADIUS: Record<Layer, number> = {
  ear: RING,
  height: HEIGHT_RING,
  low: 214,
  sub: 262,
};
/** From here up or down a speaker belongs to the height or low layer. BS.2051 has 30 and more. */
const LAYER_ELEVATION = 20;
/** A speaker straight above goes just ahead of the seat, not on top of it. */
const OVERHEAD_ELEVATION = 80;
const OVERHEAD_AT: Point = { x: 0, y: -38 };
/** Close speakers stay clear of the seat. */
const NEAREST = 0.5;
/** While it is dragged, an ear-level speaker may go this far past the ring. */
const FARTHEST = 1.2;

/** Half the size of each layer's mark. */
export const MARK: Record<Layer, { w: number; h: number }> = {
  ear: { w: 15, h: 15 },
  height: { w: 15.5, h: 15.5 },
  low: { w: 11, h: 11 },
  sub: { w: 17, h: 13 },
};

export function layerOf({ kind, elevation }: Pick<Speaker, 'kind' | 'elevation'>): Layer {
  if (kind === 'subwoofer') return 'sub';
  if (elevation >= LAYER_ELEVATION) return 'height';
  return elevation <= -LAYER_ELEVATION ? 'low' : 'ear';
}

/** The distance the ring stands for, in metres. */
export function ringDistance(speakers: readonly Speaker[]): number {
  const ear = speakers.filter((s) => layerOf(s) === 'ear');
  const far = Math.max(...(ear.length ? ear : speakers).map((s) => s.distance));
  return Number.isFinite(far) && far > 0 ? far : 1;
}

export interface Mark extends Point {
  id: string;
  layer: Layer;
  /** Its text, and where from the mark's middle. */
  label: { text: string; dx: number; dy: number; anchor: 'start' | 'middle' | 'end' };
}
export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface Plan {
  /** In reading order: front to back, left to right. */
  marks: Mark[];
  viewBox: Box;
  /** Metres to drawing units. */
  unitsPerMetre: number;
}

/**
 * With `held`, the drawing keeps that plan's scale and box: if it followed the farthest speaker
 * while that one is dragged, the room would grow and shrink under the pointer.
 */
export function planOf(speakers: readonly Speaker[], held?: Plan): Plan {
  const reach = held ? RING / held.unitsPerMetre : ringDistance(speakers);
  const farthest = held ? FARTHEST : 1;
  const placed = speakers
    .map((s) => ({ id: s.id, name: s.name, layer: layerOf(s), ...place(s, reach, farthest) }))
    .sort((a, b) => Math.round(a.y) - Math.round(b.y) || a.x - b.x);
  const marks = label(placed);
  return { marks, viewBox: held?.viewBox ?? boundsOf(marks), unitsPerMetre: RING / reach };
}

function place(speaker: Speaker, reach: number, farthest: number): Point {
  const layer = layerOf(speaker);
  if (layer === 'height' && speaker.elevation >= OVERHEAD_ELEVATION) return OVERHEAD_AT;
  const far = Math.min(
    layer === 'ear' ? farthest : 1,
    Math.max(NEAREST, speaker.distance / reach || 1),
  );
  const angle = (speaker.azimuth * Math.PI) / 180;
  const radius = LAYER_RADIUS[layer] * far;
  return { x: round(radius * Math.sin(angle)), y: round(-radius * Math.cos(angle)) };
}

const LABEL_HEIGHT = 12;
/** About a character's width at 12 px, semibold. */
const CHARACTER = 7.5;
const YOU = { x: 0, y: 0, w: 14, h: 24 };

/** Ids are short in every preset ("SL"); a longer one says less than the speaker's name. */
function labelText({ id, name }: { id: string; name: string }): string {
  const text = id.length <= 5 ? id : name;
  return text.length > 12 ? `${text.slice(0, 11)}…` : text;
}

/** Below each mark, or on the first side where it covers no mark and no other label. */
function label(placed: ({ id: string; name: string; layer: Layer } & Point)[]): Mark[] {
  const taken: { x: number; y: number; w: number; h: number }[] = [
    YOU,
    ...placed.map(({ x, y, layer }) => ({ x, y, ...MARK[layer] })),
  ];
  return placed.map(({ id, name, layer, x, y }) => {
    const text = labelText({ id, name });
    const { w, h } = MARK[layer];
    const half = (text.length * CHARACTER) / 2;
    const below = { dx: 0, dy: h + 5 + LABEL_HEIGHT / 2, anchor: 'middle' as const };
    const above = { ...below, dy: -below.dy };
    const right = { dx: w + 5 + half, dy: 0, anchor: 'start' as const };
    const left = { dx: -right.dx, dy: 0, anchor: 'end' as const };
    // Low speakers stand close behind the ear-level ones: away from the seat is free.
    const sides =
      layer === 'low' && y < 0 ? [above, right, left, below] : [below, above, right, left];
    const free = sides.find(({ dx, dy }) =>
      taken.every(
        (t) =>
          Math.abs(t.x - x - dx) >= t.w + half || Math.abs(t.y - y - dy) >= t.h + LABEL_HEIGHT / 2,
      ),
    );
    const { dx, dy, anchor } = free ?? (sides[0] as typeof below);
    taken.push({ x: x + dx, y: y + dy, w: half, h: LABEL_HEIGHT / 2 });
    const edge = anchor === 'start' ? dx - half : anchor === 'end' ? dx + half : dx;
    // Text sits on its baseline, a little under its middle.
    const label = { text, dx: edge, dy: dy + 4, anchor };
    return { id, layer, x, y, label };
  });
}

/**
 * The room itself, and whatever stands farther out, with space for its glow and label. The seat
 * stays in the middle from side to side.
 */
function boundsOf(marks: readonly Mark[]): Box {
  const MARGIN = 38;
  const reach = (of: (mark: Mark) => number) =>
    Math.ceil(Math.max(RING, ...marks.map(of)) + MARGIN);
  const [side, ahead, behind] = [
    reach((m) => Math.abs(m.x)),
    reach((m) => -m.y),
    reach((m) => m.y),
  ];
  return { x: -side, y: -ahead, width: 2 * side, height: ahead + behind };
}

/** Where a press on the drawing is in the room. The drawing is centred in `on`, undistorted. */
export function spotAt(
  press: Point,
  on: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>,
  { viewBox, unitsPerMetre }: Plan,
): Spot {
  const scale = Math.min(on.width / viewBox.width, on.height / viewBox.height);
  const x = (press.x - on.left - on.width / 2) / scale + viewBox.x + viewBox.width / 2;
  const y = (press.y - on.top - on.height / 2) / scale + viewBox.y + viewBox.height / 2;
  return { x: x / unitsPerMetre, y: -y / unitsPerMetre };
}

/** What a drag can set. Height stays: the plan looks straight down. */
export type Placement = Pick<Speaker, 'azimuth' | 'distance'>;

/** One drawn straight above has no angle to drag. */
export const canDrag = (speaker: Speaker): boolean =>
  layerOf(speaker) !== 'height' || speaker.elevation < OVERHEAD_ELEVATION;

/** This close to where it started, in drawing units, a dragged speaker keeps its distance. */
const SAME_RADIUS = 9;

/**
 * Where `speaker` stands when its mark is dragged to `spot`: whole degrees and steps of 5 cm,
 * within what the plan can draw. Going round the seat doesn't change the distance by accident.
 */
export function placementAt(speaker: Speaker, spot: Spot, { unitsPerMetre }: Plan): Placement {
  const layer = layerOf(speaker);
  const reach = RING / unitsPerMetre;
  const from = place(speaker, reach, FARTHEST);
  const radius = Math.hypot(spot.x, spot.y) * unitsPerMetre;
  const degrees = Math.round((Math.atan2(spot.x, spot.y) * 180) / Math.PI);
  const azimuth = degrees === -180 ? 180 : degrees + 0;
  if (Math.abs(radius - Math.hypot(from.x, from.y)) <= SAME_RADIUS) {
    return { azimuth, distance: speaker.distance };
  }
  const far = Math.min(
    layer === 'ear' ? FARTHEST : 1,
    Math.max(NEAREST, radius / LAYER_RADIUS[layer]),
  );
  return { azimuth, distance: Math.max(0.1, Math.round(far * reach * 20) / 20) };
}

/** One decimal, and never `-0`. */
function round(value: number): number {
  return Math.round(value * 10) / 10 + 0;
}

/** `7.1.4`: ear level, subs, height, and low speakers as a fourth number (`10.2.9.3`). */
export function layoutFormat(speakers: readonly Pick<Speaker, 'kind' | 'elevation'>[]): string {
  const count = (layer: Layer) => speakers.filter((s) => layerOf(s) === layer).length;
  const [height, low] = [count('height'), count('low')];
  const parts = [count('ear'), count('sub')];
  if (height || low) parts.push(height);
  if (low) parts.push(low);
  return parts.join('.');
}
