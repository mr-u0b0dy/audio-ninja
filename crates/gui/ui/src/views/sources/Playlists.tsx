import { useCallback, useId, useRef, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { Icon } from '../../components/Icon';
import { ConfirmButton } from '../room/ConfirmButton';
import type { Action } from '../room/useAction';
import { useRead } from '../room/useRead';
import { Items } from './Items';
import { AddButton, Row } from './Row';
import { countItems, playlistCalled } from './playlistNames';
import type { PlaylistSummary } from './playlistNames';
import { describeItem } from './queueRows';

/** Queues saved under a name. They play in place of the queue. */
export function Playlists({ act }: { act: Action }) {
  const playlists = useDaemonState((s) => s.playlists?.playlists);
  const [opened, setOpened] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  // A daemon from before there were playlists.
  if (!playlists) return null;
  const open = playlists.find((p) => p.id === opened);

  function show(id: string | null) {
    setOpened(id);
    // The button that was pressed goes away.
    heading.current?.focus();
  }

  return (
    <section className="sources__section" aria-labelledby="sources-playlists">
      <h2 id="sources-playlists" ref={heading} tabIndex={-1}>
        {open ? open.name : 'Playlists'}
      </h2>
      {open ? (
        <OnePlaylist
          key={open.id}
          playlist={open}
          act={act}
          onClose={() => {
            show(null);
          }}
        />
      ) : (
        <All playlists={playlists} act={act} onOpen={show} />
      )}
    </section>
  );
}

function usePlay(act: Action) {
  const store = useDaemonStore();
  return ({ id, name }: PlaylistSummary, item?: string) => {
    const body = item === undefined ? {} : { item };
    void act.run(`play ${name}`, () =>
      store.api.post('/playlists/{id}/play', { path: { id }, body }),
    );
  };
}

function All({
  playlists,
  act,
  onOpen,
}: {
  playlists: readonly PlaylistSummary[];
  act: Action;
  onOpen: (id: string) => void;
}) {
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const play = usePlay(act);
  return (
    <>
      {playlists.length > 0 ? (
        <ul className="source-list">
          {playlists.map((playlist) => (
            <li key={playlist.id} className="source-row">
              <Row
                title={playlist.name}
                detail={countItems(playlist.item_count)}
                press={{
                  label: `Open ${playlist.name}`,
                  onPress: () => {
                    onOpen(playlist.id);
                  },
                }}
              />
              <button
                type="button"
                className="button"
                aria-label={`Play ${playlist.name}`}
                disabled={!live || playlist.item_count === 0}
                onClick={() => {
                  play(playlist);
                }}
              >
                Play
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      <p className="sources__hint">
        {playlists.length > 0
          ? 'A playlist plays in place of the queue.'
          : 'No playlists yet. Fill the queue and press Save there, or start with an empty one.'}
      </p>
      <NameForm act={act} label="New playlist" button="Create" />
    </>
  );
}

/** Names a new playlist, or an old one again. */
function NameForm({
  act,
  label,
  button,
  renames,
  onDone,
}: {
  act: Action;
  label: string;
  button: string;
  renames?: PlaylistSummary;
  onDone?: () => void;
}) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const playlists = useDaemonState((s) => s.playlists?.playlists);
  const [typed, setTyped] = useState(renames?.name ?? '');
  const id = useId();
  const name = typed.trim();
  const same = playlistCalled(playlists, name);
  const taken = same !== undefined && same.id !== renames?.id;

  async function send() {
    if (!name || taken) return;
    const done = await act.run(renames ? `rename ${renames.name}` : `make ${name}`, () =>
      renames
        ? store.api.put('/playlists/{id}', { path: { id: renames.id }, body: { name } })
        : store.api.post('/playlists', { body: { name, empty: true, replace: false } }),
    );
    if (!done) return;
    if (!renames) setTyped('');
    onDone?.();
  }

  return (
    <form
      className="sources__field"
      onSubmit={(event) => {
        event.preventDefault();
        void send();
      }}
    >
      <label htmlFor={id}>{label}</label>
      <div className="sources__inline">
        <input
          id={id}
          value={typed}
          maxLength={64}
          autoComplete="off"
          placeholder={renames ? undefined : 'Name'}
          aria-invalid={taken}
          aria-describedby={taken ? `${id}-taken` : undefined}
          onChange={(event) => {
            setTyped(event.target.value);
          }}
        />
        <button type="submit" className="button" disabled={!live || !name || taken}>
          {button}
        </button>
      </div>
      {taken ? (
        <p id={`${id}-taken`} className="sources__problem">
          “{same.name}” is there already.
        </p>
      ) : null}
    </form>
  );
}

function OnePlaylist({
  playlist,
  act,
  onClose,
}: {
  playlist: PlaylistSummary;
  act: Action;
  onClose: () => void;
}) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const play = usePlay(act);
  const [renaming, setRenaming] = useState(false);
  const { id, name } = playlist;
  const path = { id };
  const read = useCallback((api: ApiClient) => api.get('/playlists/{id}', { path: { id } }), [id]);
  const { data: whole, problem, reload } = useRead(read, playlist.revision);

  async function remove() {
    const done = await act.run(`delete ${name}`, () =>
      store.api.delete('/playlists/{id}', { path }),
    );
    if (done) onClose();
  }

  return (
    <>
      <button type="button" className="link-button sources__back" onClick={onClose}>
        <Icon name="back" size={16} />
        All playlists
      </button>
      <div className="sources__inline">
        <button
          type="button"
          className="button"
          aria-label={`Play all in ${name}`}
          disabled={!live || playlist.item_count === 0}
          onClick={() => {
            play(playlist);
          }}
        >
          Play all
        </button>
        <AddButton
          title={name}
          disabled={!live || playlist.item_count === 0}
          onAdd={() =>
            act.run(`add ${name}`, () =>
              store.api.post('/playlists/{id}/queue', { path, body: {} }),
            )
          }
        />
      </div>
      {problem ? (
        <p className="sources__problem" role="alert">
          Couldn’t open this playlist: {problem.message}{' '}
          <button type="button" className="link-button" onClick={() => void reload()}>
            Try again
          </button>
        </p>
      ) : null}
      {whole && whole.items.length > 0 ? (
        <Items
          items={whole.items}
          source={whole}
          label={name}
          onMove={async (item, to) => {
            const done = await act.run(`move ${describeItem(item).title}`, () =>
              store.api.post('/playlists/{id}/move', { path, body: { id: item.id, to } }),
            );
            return done;
          }}
          onPlay={(item) => {
            play(playlist, item.id);
          }}
          onRemove={(item) => {
            void act.run(`remove ${describeItem(item).title}`, () =>
              store.api.delete('/playlists/{id}/items/{item}', { path: { id, item: item.id } }),
            );
          }}
        />
      ) : whole ? (
        <p className="sources__hint">
          Nothing in it yet. In the music library, choose where + adds to.
        </p>
      ) : null}
      {renaming ? (
        <NameForm
          act={act}
          label="New name"
          button="Rename"
          renames={playlist}
          onDone={() => {
            setRenaming(false);
          }}
        />
      ) : null}
      <div className="sources__inline">
        {renaming ? null : (
          <button
            type="button"
            className="button"
            disabled={!live}
            onClick={() => {
              setRenaming(true);
            }}
          >
            Rename
          </button>
        )}
        <ConfirmButton
          question={`Delete “${name}”? The music stays.`}
          confirm="Delete playlist"
          disabled={!live}
          onConfirm={() => void remove()}
        >
          Delete
        </ConfirmButton>
      </div>
    </>
  );
}
