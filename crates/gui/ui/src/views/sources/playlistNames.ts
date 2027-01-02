/** Small things about playlists that several sections need. */
import type { Schemas } from '../../api';

export type PlaylistSummary = Schemas['PlaylistSummary'];

/** The daemon tells names apart without upper and lower case. */
export function playlistCalled(
  playlists: readonly PlaylistSummary[] | undefined,
  name: string,
): PlaylistSummary | undefined {
  return playlists?.find((p) => p.name.toLowerCase() === name.toLowerCase());
}

export function countItems(n: number): string {
  return n === 0 ? 'Empty' : n === 1 ? '1 track' : `${n} tracks`;
}
