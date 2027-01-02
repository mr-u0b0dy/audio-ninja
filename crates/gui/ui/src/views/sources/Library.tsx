import { useCallback, useEffect, useId, useRef, useState } from 'react';

import { useDaemonState } from '../../api';
import type { ApiClient } from '../../api';
import { Icon } from '../../components/Icon';
import type { Action } from '../room/useAction';
import { useRead } from '../room/useRead';
import { Folder } from './Folder';
import { Found } from './Found';
import { Names } from './Names';
import { useLibraryActions } from './libraryActions';
import { hasOnlyUploads, useAgain } from './libraryRows';

const SHELVES = { folders: 'Folders', artists: 'Artists', albums: 'Albums' } as const;
type Shelf = keyof typeof SHELVES;
/** After the last letter, before the search starts. */
const TYPING_MS = 250;

/** The music on the daemon's computer. `stored` counts the files that were sent to it. */
export function Library({ act, stored }: { act: Action; stored: number }) {
  /** What is open, and what it was opened from: folders, artists and albums by library path. */
  const [places, setPlaces] = useState<string[]>([]);
  const [shelf, setShelf] = useState<Shelf>('folders');
  const [typed, setTyped] = useState('');
  const query = useSettled(typed.trim());
  const path = places.at(-1) ?? '';
  const folders = useDaemonState((s) => s.config?.stored?.config?.library);
  const follows = [folders, stored];
  const read = useCallback(
    (api: ApiClient) => api.get('/library', { query: path ? { path } : {} }),
    [path],
  );
  const { data: listing, problem, reload } = useRead(read, follows);
  const heading = useRef<HTMLHeadingElement>(null);
  const playlists = useDaemonState((s) => s.playlists?.playlists);
  const [chosen, setChosen] = useState('');
  /** The playlist that + adds to; undefined is the queue, also once it is deleted. */
  const target = playlists?.find((p) => p.id === chosen);
  const actions = useLibraryActions(act, target);
  const id = useId();
  useAgain(listing?.tracks.some((t) => t.status === 'unread') ?? false, reload);

  function go(to: string[]) {
    setPlaces(to);
    // The button that was pressed goes away with the old folder.
    heading.current?.focus();
  }
  const open = (to: string) => {
    go([...places, to]);
  };

  if (!listing && !problem) return null;
  // What is on screen stays until the next place is read.
  const inside = Boolean(problem ? path : listing?.path);
  const searching = !inside && query !== '';
  const before =
    places.length > 1
      ? 'Back'
      : query
        ? 'Back to the search'
        : `All ${SHELVES[shelf].toLowerCase()}`;
  const empty = listing && hasOnlyUploads(listing) && listing.index.tracks === 0;
  return (
    <section className="sources__section" aria-labelledby="sources-library">
      <h2 id="sources-library" ref={heading} tabIndex={-1}>
        {listing?.path ? listing.name : 'Music library'}
      </h2>
      {empty && !typed ? null : (
        <div className="sources__field">
          <label htmlFor={`${id}-search`}>Search your music</label>
          <input
            id={`${id}-search`}
            type="search"
            placeholder="Song, artist or album"
            autoComplete="off"
            maxLength={200}
            value={typed}
            onChange={(event) => {
              setTyped(event.target.value);
              setPlaces([]);
            }}
          />
        </div>
      )}
      {problem ? (
        <p className="sources__problem" role={path ? 'alert' : undefined}>
          Couldn’t open {path ? 'this folder' : 'the music library'}: {problem.message}{' '}
          <button type="button" className="link-button" onClick={() => void reload()}>
            Try again
          </button>
        </p>
      ) : null}
      {inside ? (
        <button
          type="button"
          className="link-button sources__back"
          onClick={() => {
            go(problem ? [] : places.slice(0, -1));
          }}
        >
          <Icon name="back" size={16} />
          {problem && !query ? `All ${SHELVES[shelf].toLowerCase()}` : before}
        </button>
      ) : empty || searching || !listing ? null : (
        <div className="segments" role="radiogroup" aria-label="Show the library by">
          {Object.entries(SHELVES).map(([key, label]) => (
            <label key={key}>
              <input
                type="radio"
                name={`${id}-shelf`}
                checked={shelf === key}
                onChange={() => {
                  setShelf(key as Shelf);
                }}
              />
              {label}
            </label>
          ))}
        </div>
      )}
      {(inside || searching) && !problem && playlists && playlists.length > 0 ? (
        <div className="sources__field sources__field--row">
          <label htmlFor={`${id}-to`}>+ adds to</label>
          <select
            id={`${id}-to`}
            value={target?.id ?? ''}
            onChange={(event) => {
              setChosen(event.target.value);
            }}
          >
            <option value="">The queue</option>
            {playlists.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </div>
      ) : null}
      {problem || !listing ? null : searching ? (
        <Found key={query} query={query} follows={follows} actions={actions} onOpen={open} />
      ) : inside || shelf === 'folders' ? (
        <Folder key={listing.path} listing={listing} actions={actions} onOpen={open} />
      ) : (
        <Names key={shelf} kind={shelf} follows={follows} live={actions.live} onOpen={open} />
      )}
    </section>
  );
}

/** `text` once it hasn't changed for a moment; nothing at once. */
function useSettled(text: string): string {
  const [settled, setSettled] = useState(text);
  useEffect(() => {
    const timer = setTimeout(
      () => {
        setSettled(text);
      },
      text ? TYPING_MS : 0,
    );
    return () => {
      clearTimeout(timer);
    };
  }, [text]);
  return settled;
}
