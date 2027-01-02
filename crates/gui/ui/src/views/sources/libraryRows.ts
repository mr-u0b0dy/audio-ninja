/** What the parts of the music library share. */
import { useEffect } from 'react';

import type { Schemas } from '../../api';
import { formatTime } from '../../player/nowPlaying';
import { countItems } from './playlistNames';

/** Rows drawn at first and with each "Show more": a folder can hold thousands. */
export const LIBRARY_STEP = 100;
/** The daemon reads tags in the background: ask again while some are missing. */
const TAGS_MS = 2000;

/** Ask again every moment while `missing`. */
export function useAgain(missing: boolean, reload: () => Promise<void>) {
  useEffect(() => {
    if (!missing) return;
    const timer = setInterval(() => void reload(), TAGS_MS);
    return () => {
      clearInterval(timer);
    };
  }, [missing, reload]);
}

const count = (n: number, what: string) => (n === 1 ? `1 ${what}` : `${n} ${what}s`);

/** "3 albums · 24 tracks" */
export function describeArtist({
  album_count: albums,
  track_count: tracks,
}: Schemas['LibraryArtist']): string {
  return [albums > 0 ? count(albums, 'album') : null, countItems(tracks)]
    .filter(Boolean)
    .join(' · ');
}

/** "The Lowlands · 12 tracks" */
export function describeAlbum({ artist, track_count }: Schemas['LibraryAlbum']): string {
  return `${artist ?? 'Several artists'} · ${countItems(track_count)}`;
}

/** "The Lowlands · Tidal Lines · 4:05": among others, whose it is counts more than its format. */
export function describeFound(track: Schemas['LibraryTrack']): string {
  const { artist, album, duration_secs: seconds } = track;
  const length = seconds === null ? null : formatTime(seconds);
  return [artist, album, length].filter(Boolean).join(' · ');
}

/** Whether `listing` is the library's folders, and the user has added none. */
export const hasOnlyUploads = ({ path, folders }: Schemas['LibraryListing']): boolean =>
  !path && folders.every((f) => f.path === 'uploads');
