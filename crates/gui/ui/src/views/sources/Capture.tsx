import { useId, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { isThisComputer } from '../../daemons/known';
import { captureDevices } from './files';
import type { Action } from '../room/useAction';
import { useRead } from '../room/useRead';

const readInputs = (api: ApiClient) => api.get('/input/devices');

/** Playing an input of the daemon's computer. Capturing everything it plays comes with D1. */
export function Capture({ act }: { act: Action }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const playing = useDaemonState((s) => s.transport?.live?.device);
  const inputs = useRead(readInputs);
  const [chosen, setChosen] = useState<string | null>(null);
  const id = useId();

  if (!inputs.data && !inputs.problem) return null;
  const names = captureDevices(inputs.data ?? []);
  const device = chosen !== null && names.includes(chosen) ? chosen : (playing ?? names[0]);
  const here = isThisComputer(store.daemon.address);

  function play(name: string) {
    void act.run(`play ${name}`, async () => {
      await store.api.post('/transport/load-input', { body: { device: name } });
      await store.api.post('/transport/play');
    });
  }

  return (
    <section className="sources__section" aria-labelledby="sources-capture">
      <h2 id="sources-capture">{here ? 'This computer' : 'The computer running Audio Ninja'}</h2>
      {inputs.problem ? (
        <p className="sources__problem">
          Couldn’t list its inputs: {inputs.problem.message}{' '}
          <button type="button" className="link-button" onClick={() => void inputs.reload()}>
            Try again
          </button>
        </p>
      ) : names.length > 0 ? (
        <>
          <div className="sources__field">
            <label htmlFor={id}>Capture</label>
            <select
              id={id}
              value={device}
              onChange={(event) => {
                setChosen(event.target.value);
              }}
            >
              {names.map((name) => (
                <option key={name}>{name}</option>
              ))}
            </select>
          </div>
          <button
            type="button"
            className="button button--strong"
            disabled={!live || device === undefined}
            onClick={() => {
              if (device !== undefined) play(device);
            }}
          >
            Play this input
          </button>
        </>
      ) : (
        <p className="sources__hint">No line in, microphone or other input found.</p>
      )}
      <p className="sources__hint">
        Playing everything the computer plays isn’t in this build. On Linux, an input called
        “Monitor of …” does the same.
      </p>
    </section>
  );
}
