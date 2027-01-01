/** Words and numbers for a place to sit. Places are in metres from the main seat. */
import type { Spot } from './geometry';

/** As far as the daemon allows. */
const FARTHEST_M = 10;
/** Nobody taps, or sits, more exactly. */
const STEP_M = 0.05;
/** A tap this close to the main seat means that one. */
const MAIN_WITHIN_M = 0.15;

const step = (metres: number) => Math.round(metres / STEP_M) * STEP_M;
const centimetres = (metres: number) => Math.round(metres * 100) / 100 + 0;

/** The place to ask the daemon for after a tap or a key. */
export function seatAt({ x, y }: Spot, within = MAIN_WITHIN_M): Spot {
  const far = Math.hypot(x, y);
  if (far < within) return { x: 0, y: 0 };
  // A step inward, so that rounding doesn't go over it.
  const scale = Math.min(1, (FARTHEST_M - STEP_M) / far);
  return { x: centimetres(step(x * scale)), y: centimetres(step(y * scale)) };
}

/** `1.2 m left, 0.3 m ahead`, or `the main seat`. */
export function describePlace({ x, y }: Spot): string {
  const parts = [
    ...(x === 0 ? [] : [`${metres(x)} ${x < 0 ? 'left' : 'right'}`]),
    ...(y === 0 ? [] : [`${metres(y)} ${y < 0 ? 'back' : 'ahead'}`]),
  ];
  return parts.join(', ') || 'the main seat';
}

const metres = (value: number) => `${String(centimetres(Math.abs(value)))} m`;
