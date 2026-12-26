import { useId, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import { receiverRows, whatTheySee } from './receiverRows';
import type { ReceiverRow } from './receiverRows';
import type { Action } from '../room/useAction';

/** What phones and apps can play to, each with its switch. Names and ports are in Settings (J8). */
export function PhonesAndApps({ act }: { act: Action }) {
  const receivers = useDaemonState((s) => s.receivers);
  if (!receivers) return null;
  return (
    <section className="sources__section" aria-labelledby="sources-phones">
      <h2 id="sources-phones">Phones and apps</h2>
      <p className="sources__hint">{whatTheySee(receivers)}</p>
      <ul className="source-list">
        {receiverRows(receivers).map((row) => (
          <ReceiverSwitch key={row.id} row={row} act={act} />
        ))}
      </ul>
    </section>
  );
}

function ReceiverSwitch({ row, act }: { row: ReceiverRow; act: Action }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [waiting, setWaiting] = useState(false);
  const id = useId();
  const { label, on, detail, tone } = row;

  async function change(enabled: boolean) {
    setWaiting(true);
    await act.run(`turn ${label} ${enabled ? 'on' : 'off'}`, () =>
      store.api.post('/receivers/{id}', { path: { id: row.id }, body: { enabled } }),
    );
    setWaiting(false);
  }

  const text = (
    <span className="source-row__text">
      <span id={`${id}-name`} className="source-row__title">
        {label}
      </span>
      <span id={`${id}-detail`} className={`source-row__detail source-row__detail--${tone}`}>
        {detail}
      </span>
    </span>
  );
  if (on === null) {
    return (
      <li className="source-row source-row--missing">
        <div className="source-row__main">{text}</div>
      </li>
    );
  }
  return (
    <li className="source-row">
      <label className="source-row__main">
        {text}
        <input
          type="checkbox"
          role="switch"
          aria-labelledby={`${id}-name`}
          aria-describedby={`${id}-detail`}
          checked={on}
          disabled={!live || waiting}
          onChange={(event) => void change(event.target.checked)}
        />
      </label>
    </li>
  );
}
