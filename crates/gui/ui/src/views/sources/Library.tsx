import { useCallback, useEffect, useId, useRef, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { Icon } from '../../components/Icon';
import { AddButton, Row } from './Row';
import { describeTrack } from './files';
import { addToPlaylist, addToQueue, playNow } from './play';
import type { Action } from '../room/useAction';
import { href } from '../../shell/router';
import { useRead } from '../room/useRead';

/** Rows drawn at first and with each "Show more": a folder can hold thousands. */
const STEP = 100;
/** The daemon reads tags in the background: ask again while some are missing. */
const TAGS_MS = 2000;

/** The music on the daemon's computer. `stored` counts the files that were sent to it. */
export function Library({ act, stored }: { act: Action; stored: number }) {
  const [path, setPath] = useState('');
  const folders = useDaemonState((s) => s.config?.stored?.config?.library);
  const read = useCallback(
    (api: ApiClient) => api.get('/library', { query: path ? { path } : {} }),
    [path],
  );
  const { data: listing, problem, reload } = useRead(read, [folders, stored]);
  const heading = useRef<HTMLHeadingElement>(null);
  const playlists = useDaemonState((s) => s.playlists?.playlists);
  const [chosen, setChosen] = useState('');
  /** The playlist that + adds to; undefined is the queue, also once it is deleted. */
  const target = playlists?.find((p) => p.id === chosen);
  const id = useId();

  const unread = listing?.tracks.some((t) => t.status === 'unread') ?? false;
  useEffect(() => {
    if (!unread) return;
    const timer = setInterval(() => void reload(), TAGS_MS);
    return () => {
      clearInterval(timer);
    };
  }, [unread, reload]);

  function open(to: string) {
    setPath(to);
    // The button that was pressed goes away with the old folder.
    heading.current?.focus();
  }

  if (!listing && !problem) return null;
  return (
    <section className="sources__section" aria-labelledby="sources-library">
      <h2 id="sources-library" ref={heading} tabIndex={-1}>
        {listing?.path ? listing.name : 'Music library'}
      </h2>
      {problem ? (
        <p className="sources__problem" role={path ? 'alert' : undefined}>
          Couldn’t open {path ? 'this folder' : 'the music library'}: {problem.message}{' '}
          <button type="button" className="link-button" onClick={() => void reload()}>
            Try again
          </button>
        </p>
      ) : null}
      {listing?.parent != null || (problem && path) ? (
        <button
          type="button"
          className="link-button sources__back"
          onClick={() => {
            open(problem ? '' : (listing?.parent ?? ''));
          }}
        >
          <Icon name="back" size={16} />
          {listing?.parent && !problem ? 'Back' : 'All folders'}
        </button>
      ) : null}
      {listing?.path && !problem && playlists && playlists.length > 0 ? (
        <div className="sources__field sources__field--row">
          <label htmlFor={id}>+ adds to</label>
          <select
            id={id}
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
      {listing && !problem ? (
        <Folder key={listing.path} listing={listing} act={act} target={target} onOpen={open} />
      ) : null}
    </section>
  );
}

function Folder({
  listing,
  act,
  target,
  onOpen,
}: {
  listing: Schemas['LibraryListing'];
  act: Action;
  target: Schemas['PlaylistSummary'] | undefined;
  onOpen: (path: string) => void;
}) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [shown, setShown] = useState(STEP);
  const { path, name, folders, tracks, truncated } = listing;
  const count = folders.length + tracks.length;

  const play = (what: string, title: string) => {
    void act.run(`play ${title}`, () => playNow(store, { library: what }));
  };
  const add = (what: string, title: string) => () =>
    act.run(`add ${title}`, () =>
      target ? addToPlaylist(store, target.id, what) : addToQueue(store, { library: what }),
    );
  const to = target?.name ?? 'the queue';

  if (count === 0) {
    return path ? <p className="sources__hint">Nothing to play in this folder.</p> : <NoFolders />;
  }
  const onlyUploads = !path && folders.every((f) => f.path === 'uploads');
  return (
    <>
      {path ? (
        <div className="sources__inline">
          <button
            type="button"
            className="button"
            aria-label={`Play all in ${name}`}
            disabled={!live}
            onClick={() => {
              play(path, name);
            }}
          >
            Play all
          </button>
          <AddButton title={name} to={to} disabled={!live} onAdd={add(path, name)} />
        </div>
      ) : null}
      <ul className="source-list">
        {folders.slice(0, shown).map((folder) => (
          <li key={folder.path} className="source-row">
            <Row
              title={folder.name}
              detail={folder.available ? 'Folder' : 'Not available now'}
              icon="folder"
              press={{
                label: `Open ${folder.name}`,
                disabled: !live || !folder.available,
                onPress: () => {
                  onOpen(folder.path);
                },
              }}
            />
          </li>
        ))}
        {tracks.slice(0, Math.max(0, shown - folders.length)).map((track) => {
          const off = !live || track.status === 'unreadable';
          return (
            <li key={track.path} className="source-row">
              <Row
                title={track.title}
                detail={describeTrack(track)}
                press={{
                  label: `Play ${track.title}`,
                  disabled: off,
                  onPress: () => {
                    play(track.path, track.title);
                  },
                }}
              />
              <AddButton
                title={track.title}
                to={to}
                disabled={off}
                onAdd={add(track.path, track.title)}
              />
            </li>
          );
        })}
      </ul>
      {onlyUploads ? <NoFolders /> : null}
      {count > shown ? (
        <button
          type="button"
          className="button"
          onClick={() => {
            setShown(shown + STEP);
          }}
        >
          Show more, {count - shown} left
        </button>
      ) : truncated ? (
        <p className="sources__hint">This folder holds more than can be shown here.</p>
      ) : null}
    </>
  );
}

function NoFolders() {
  return (
    <p className="sources__hint">
      No music folders yet. <a href={href('settings', 'library')}>Add one in Settings</a>.
    </p>
  );
}
