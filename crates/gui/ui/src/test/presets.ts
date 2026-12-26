/** Every preset layout the app ships, read from the file the daemon reads. */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { parse } from 'smol-toml';

import type { Speaker } from '../room/geometry';

const FILE = resolve(import.meta.dirname, '../../../../core/presets/layouts.toml');

interface PresetFile {
  names: Record<string, string>;
  presets: {
    id: string;
    speakers: (string | { id: string; label: string; name?: string; elevation?: number })[];
  }[];
}

export function readPresets(file = FILE): {
  name: string;
  speakers: (Speaker & { label: string })[];
}[] {
  const { names, presets } = parse(readFileSync(file, 'utf8')) as unknown as PresetFile;
  return presets.map(({ id: name, speakers }) => ({
    name,
    speakers: speakers.map((entry) => {
      const [shortId = '', shortLabel = ''] = typeof entry === 'string' ? entry.split(' ') : [];
      const { id, label, ...own } =
        typeof entry === 'string' ? { id: shortId, label: shortLabel } : entry;
      const { azimuth, elevation } = nominal(label);
      return {
        id,
        label,
        name: names[id] ?? id,
        kind: label.startsWith('LFE') ? 'subwoofer' : 'full_range',
        azimuth,
        elevation,
        distance: 1,
        ...own,
      } satisfies Speaker & { label: string };
    }),
  }));
}

/** Where a BS.2051 label is, as in `Label::nominal` (`crates/core/src/layout.rs`). */
function nominal(label: string): Pick<Speaker, 'azimuth' | 'elevation'> {
  const sub = /^LFE(\d)$/.exec(label)?.[1];
  if (sub) return { azimuth: [-45, 45, -135, 135][Number(sub) - 1] ?? 0, elevation: -30 };
  const [, layer = '', angle] = /^([MUTB])([+-]\d{3})$/.exec(label) ?? [];
  const elevation = { M: 0, U: 30, T: 90, B: -30 }[layer];
  if (elevation === undefined) throw new Error(`Not a BS.2051 label: ${label}`);
  return { azimuth: 0 - Number(angle), elevation };
}
