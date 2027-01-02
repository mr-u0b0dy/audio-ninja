import { useCallback, useState } from 'react';
import type { ReactNode } from 'react';

import type { ApiClient } from '../../api';
import { useRead } from '../room/useRead';
import { AlbumRows, ArtistRows } from './Names';
import { StillReading } from './StillReading';
import { TrackRow } from './TrackRow';
import { LIBRARY_STEP, describeFound, useAgain } from './libraryRows';
import type { LibraryActions } from './libraryActions';

/** Artists and albums drawn at first, so that the tracks are in sight too. */
const FEW = 5;
const SOME = 50;
const KINDS = ['artists', 'albums', 'tracks'] as const;
type Kind = (typeof KINDS)[number];

/** What a search for `query` finds. `follows` changes when the library does. */
export function Found({
  query,
  follows,
  actions,
  onOpen,
}: {
  query: string;
  follows: unknown;
  actions: LibraryActions;
  onOpen: (path: string) => void;
}) {
  const [most, setMost] = useState({ artists: FEW, albums: FEW, tracks: SOME });
  const limit = Math.max(most.artists, most.albums, most.tracks);
  const read = useCallback(
    async (api: ApiClient) => ({
      query,
      ...(await api.get('/library/search', { query: { q: query, limit } })),
    }),
    [query, limit],
  );
  const { data, problem, reload } = useRead(read, follows);
  useAgain(data?.index.scanning ?? false, reload);
  const { live } = actions;

  if (problem) {
    return (
      <p className="sources__problem" role="alert">
        Couldn’t search: {problem.message}{' '}
        <button type="button" className="link-button" onClick={() => void reload()}>
          Try again
        </button>
      </p>
    );
  }
  if (!data) return null;
  const { totals } = data;
  const any = KINDS.some((kind) => totals[kind] > 0);
  const rows: Record<Kind, ReactNode> = {
    artists: (
      <ArtistRows artists={data.artists.slice(0, most.artists)} live={live} onOpen={onOpen} />
    ),
    albums: <AlbumRows albums={data.albums.slice(0, most.albums)} live={live} onOpen={onOpen} />,
    tracks: data.tracks
      .slice(0, most.tracks)
      .map((track) => (
        <TrackRow key={track.path} track={track} detail={describeFound(track)} actions={actions} />
      )),
  };
  return (
    <>
      <p className="sources__hint" role="status">
        {any
          ? KINDS.filter((kind) => totals[kind] > 0)
              .map((kind) => inWords(totals[kind], kind))
              .join(', ')
          : `Nothing found for “${data.query}”.`}
      </p>
      <StillReading index={data.index} />
      {KINDS.filter((kind) => totals[kind] > 0).map((kind) => (
        <div key={kind} className="sources__found">
          <h3>{TITLES[kind]}</h3>
          <ul className="source-list" aria-label={TITLES[kind]}>
            {rows[kind]}
          </ul>
          {totals[kind] > most[kind] ? (
            <button
              type="button"
              className="link-button"
              onClick={() => {
                setMost({ ...most, [kind]: Math.max(most[kind], SOME) + LIBRARY_STEP });
              }}
            >
              More {kind}, {totals[kind] - most[kind]} left
            </button>
          ) : null}
        </div>
      ))}
    </>
  );
}

const TITLES: Record<Kind, string> = { artists: 'Artists', albums: 'Albums', tracks: 'Tracks' };

/** "1 artist", "12 tracks" */
const inWords = (n: number, kind: Kind) => `${n} ${n === 1 ? kind.slice(0, -1) : kind}`;
