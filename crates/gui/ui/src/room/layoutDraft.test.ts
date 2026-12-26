import { describe, expect, it } from 'vitest';

import { presets, speakers } from '../test/room';
import {
  addSpeaker,
  changeSpeaker,
  positionsIn,
  problemOf,
  removeSpeaker,
  sameLayout,
  takePosition,
  toRequest,
} from './layoutDraft';
import type { LayoutDraft } from './layoutDraft';

const living: LayoutDraft = {
  name: 'Living room',
  based_on: '5.1',
  speakers: speakers('FL', 'FR'),
};
const positions = positionsIn(presets().presets);
const at = (label: string) => positions.find((p) => p.label === label) ?? null;

describe('a draft', () => {
  it('is sent without what the daemon works out, and with a tidy name', () => {
    const { speakers: sent = [], ...rest } = toRequest({ ...living, name: ' Living room ' });
    expect(rest).toEqual({ name: 'Living room', based_on: '5.1' });
    expect(sent[0]).toEqual({
      id: 'FL',
      name: 'Front left',
      label: 'M+030',
      kind: 'full_range',
      azimuth: -30,
      elevation: 0,
      distance: 1,
      max_spl_db: 110,
      latency: 0,
    });
  });

  it('is unchanged when only the order of its fields differs, or a change is taken back', () => {
    const [left, right] = speakers('FL', 'FR');
    const reversed = Object.fromEntries(Object.entries(left ?? {}).reverse());
    expect(sameLayout(living, { ...living, speakers: [reversed, right] as never })).toBe(true);
    const moved = changeSpeaker(living, 'FL', { azimuth: -40 });
    expect(sameLayout(living, moved)).toBe(false);
    expect(sameLayout(living, changeSpeaker(moved, 'FL', { azimuth: -30 }))).toBe(true);
  });

  it('needs a name, a speaker and names for its speakers', () => {
    expect(problemOf(living)).toBeNull();
    expect(problemOf({ ...living, name: ' ' })).toBe('Give the layout a name.');
    expect(problemOf(changeSpeaker(living, 'FR', { name: '' }))).toBe('Give speaker FR a name.');
    const empty = removeSpeaker(removeSpeaker(living, 'FL'), 'FR');
    expect(problemOf(empty)).toBe('A layout needs at least one speaker.');
  });
});

describe('a new speaker', () => {
  it('goes into the widest gap, with an id of its own', () => {
    const one = addSpeaker(living);
    expect(one.draft.speakers[2]).toMatchObject({ id: 'S1', azimuth: 180, distance: 1 });
    const two = addSpeaker(one.draft);
    expect(two.id).toBe('S2');
    expect(Math.abs(two.draft.speakers[3]?.azimuth ?? 0)).toBe(105);
  });

  it('takes the id and name of the standard place it is given, until it has its own', () => {
    const { draft, id } = addSpeaker(living);
    const added = draft.speakers.find((s) => s.id === id);
    if (!added) throw new Error('not added');
    const placed = takePosition(draft, added, at('U+030'), positions, true);
    expect(placed.id).toBe('TFL');
    const speaker = placed.draft.speakers[2];
    expect(speaker).toMatchObject({ name: 'Top front left', label: 'U+030', elevation: 30 });
    if (!speaker) throw new Error('gone');

    const sub = takePosition(placed.draft, speaker, at('LFE1'), positions, true);
    expect(sub.draft.speakers[2]).toMatchObject({ id: 'LFE', kind: 'subwoofer' });
    const own = { ...speaker, name: 'Old Yamaha' };
    expect(takePosition(draft, own, at('M+110'), positions, true).draft.speakers).toHaveLength(3);
    const free = takePosition(placed.draft, speaker, null, positions, true);
    expect(free.draft.speakers[2]).not.toHaveProperty('label');
  });
});

it('keeps the id of a saved speaker, which its wiring goes by', () => {
  const left = living.speakers[0];
  if (!left) throw new Error('no speaker');
  const { draft, id } = takePosition(living, left, at('M+110'), positions, false);
  expect(id).toBe('FL');
  expect(draft.speakers[0]).toMatchObject({ id: 'FL', label: 'M+110', azimuth: -110 });
});
