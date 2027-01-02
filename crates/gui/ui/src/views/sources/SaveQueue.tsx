import { useId, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { Action } from '../room/useAction';
import { playlistCalled } from './playlistNames';

/** Asks for a name, and saves the whole queue under it. */
export function SaveQueue({ act, onSaved }: { act: Action; onSaved: (name: string) => void }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const playlists = useDaemonState((s) => s.playlists?.playlists);
  const [typed, setTyped] = useState('');
  const id = useId();
  const name = typed.trim();
  const same = playlistCalled(playlists, name);

  async function save() {
    if (!name) return;
    const body = { name, replace: same !== undefined, empty: false };
    const done = await act.run('save the queue', () => store.api.post('/playlists', { body }));
    if (done) onSaved(name);
  }

  return (
    <form
      className="sources__field"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <label htmlFor={id}>Save the queue as</label>
      <div className="sources__inline">
        <input
          id={id}
          value={typed}
          maxLength={64}
          autoComplete="off"
          // It appears because its button was pressed.
          autoFocus
          aria-describedby={same ? `${id}-same` : undefined}
          onChange={(event) => {
            setTyped(event.target.value);
          }}
        />
        <button type="submit" className="button button--strong" disabled={!live || !name}>
          {same ? 'Replace' : 'Save'}
        </button>
      </div>
      {same ? (
        <p id={`${id}-same`} className="sources__hint">
          “{same.name}” is there already. The queue takes the place of what is in it.
        </p>
      ) : null}
    </form>
  );
}
