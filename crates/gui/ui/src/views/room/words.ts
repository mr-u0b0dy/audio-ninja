import type { Speaker } from '../../room/geometry';

/** With a real minus sign, and never "-0". */
export function formatNumber(value: number, digits: number): string {
  const text = value.toFixed(digits);
  return Number(text) === 0 ? text.replace('-', '') : text.replace('-', '−');
}

/** What `formatNumber` and a unit make, typed by hand: "-45", "−45°", "2,4 m". */
export function parseNumber(text: string, unit: string): number | null {
  const bare = text.replace('−', '-').replace(',', '.').trim();
  const number = bare.endsWith(unit.trim()) ? bare.slice(0, -unit.trim().length).trim() : bare;
  if (!/^[+-]?(\d+\.?\d*|\.\d+)$/.test(number)) return null;
  return Number(number);
}

export function formatDb(db: number): string {
  const text = formatNumber(db, 1);
  return `${db > 0 && !text.startsWith('0.0') ? '+' : ''}${text} dB`;
}

/** "SL · 110° left · 2.6 m". */
export function describePlace(speaker: Speaker): string {
  const { id, azimuth, elevation, distance } = speaker;
  const side = Math.round(Math.abs(azimuth));
  const parts = [id];
  if (side === 0) parts.push('straight ahead');
  else if (side === 180) parts.push('straight behind');
  else parts.push(`${side}° ${azimuth < 0 ? 'left' : 'right'}`);
  const up = Math.round(elevation);
  if (up !== 0) parts.push(`${Math.abs(up)}° ${up > 0 ? 'up' : 'down'}`);
  parts.push(`${distance.toFixed(1)} m`);
  return parts.join(' · ');
}

/** "Front left, Centre and 3 more". */
export function listNames(names: readonly string[], most = 3): string {
  const shown = names.length > most ? names.slice(0, most - 1) : [...names];
  const rest = names.length - shown.length;
  const all = rest > 0 ? [...shown, `${rest} more`] : shown;
  const last = all.pop() ?? '';
  return all.length ? `${all.join(', ')} and ${last}` : last;
}
