import { useCallback, useState } from 'react';

import type { ApiClient, Schemas } from '../../api';
import { useRead } from '../room/useRead';
import { Row } from './Row';
import { StillReading } from './StillReading';
import { LIBRARY_STEP, describeAlbum, describeArtist, useAgain } from './libraryRows';

type Artist = Schemas['LibraryArtist'];
type Album = Schemas['LibraryAlbum'];

/** Rows that open an artist. */
export function ArtistRows({ artists, live, onOpen }: RowsProps & { artists: Artist[] }) {
  return artists.map((artist) => (
    <li key={artist.path} className="source-row">
      <Row
        title={artist.name}
        detail={describeArtist(artist)}
        icon="artist"
        press={{
          label: `Open ${artist.name}`,
          disabled: !live,
          onPress: () => {
            onOpen(artist.path);
          },
        }}
      />
    </li>
  ));
}

/** Rows that open an album. */
export function AlbumRows({ albums, live, onOpen }: RowsProps & { albums: Album[] }) {
  return albums.map((album) => (
    <li key={album.path} className="source-row">
      <Row
        title={album.name}
        detail={describeAlbum(album)}
        icon="album"
        press={{
          label: `Open ${album.name}`,
          disabled: !live,
          onPress: () => {
            onOpen(album.path);
          },
        }}
      />
    </li>
  ));
}

interface RowsProps {
  live: boolean;
  onOpen: (path: string) => void;
}

/** All artists or all albums, by name. `follows` changes when the library does. */
export function Names({
  kind,
  follows,
  live,
  onOpen,
}: RowsProps & { kind: 'artists' | 'albums'; follows: unknown }) {
  const [shown, setShown] = useState(LIBRARY_STEP);
  const read = useCallback(
    async (api: ApiClient) => {
      const query = { limit: shown };
      if (kind === 'artists') {
        const { artists, ...rest } = await api.get('/library/artists', { query });
        return { artists, albums: [], ...rest };
      }
      const { albums, ...rest } = await api.get('/library/albums', { query });
      return { artists: [], albums, ...rest };
    },
    [kind, shown],
  );
  const { data, problem, reload } = useRead(read, follows);
  useAgain(data?.index.scanning ?? false, reload);

  if (problem) {
    return (
      <p className="sources__problem" role="alert">
        Couldn’t list the {kind}: {problem.message}{' '}
        <button type="button" className="link-button" onClick={() => void reload()}>
          Try again
        </button>
      </p>
    );
  }
  if (!data) return null;
  const left = data.total - data.artists.length - data.albums.length;
  return (
    <>
      <StillReading index={data.index} />
      {data.total === 0 && !data.index.scanning ? (
        <p className="sources__hint">No {kind} yet: they come from the tags in your music files.</p>
      ) : null}
      <ul className="source-list">
        <ArtistRows artists={data.artists} live={live} onOpen={onOpen} />
        <AlbumRows albums={data.albums} live={live} onOpen={onOpen} />
      </ul>
      {left > 0 ? (
        <button
          type="button"
          className="button"
          onClick={() => {
            setShown(shown + LIBRARY_STEP);
          }}
        >
          Show more, {left} left
        </button>
      ) : null}
    </>
  );
}
