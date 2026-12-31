import { useId, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { isThisComputer } from '../../daemons/known';
import { NOISE_REDUCTION, captureDevices } from './files';
import type { Action } from '../room/useAction';
import { useRead } from '../room/useRead';

const readInputs = (api: ApiClient) => api.get('/input/devices');
const readSystem = (api: ApiClient) => api.get('/input/system');

/** Playing what the daemon's computer plays, or one of its inputs. */
export function Capture({ act }: { act: Action }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const playing = useDaemonState((s) => s.transport?.live?.device);
  const inputs = useRead(readInputs);
  const system = useRead(readSystem);
  const [chosen, setChosen] = useState<string | null>(null);
  const id = useId();

  if (!inputs.data && !inputs.problem) return null;
  const names = captureDevices(inputs.data ?? []);
  const device = [chosen, playing].find((name) => name && names.includes(name)) ?? names[0];
  // Older daemons don't say.
  const noise = inputs.data?.find((d) => d.name === device)?.noise_reduction;
  const here = isThisComputer(store.daemon.address);

  function reduceNoise(level: Schemas['NoiseReduction']) {
    if (device === undefined) return;
    void act.run('change the noise reduction', async () => {
      await store.api.post('/input/noise-reduction', { body: { device, level } });
      await inputs.reload();
    });
  }

  function play(input: string, name = input) {
    void act.run(`play ${name}`, async () => {
      await store.api.post('/transport/load-input', { body: { device: input } });
      await store.api.post('/transport/play');
    });
  }

  return (
    <section className="sources__section" aria-labelledby="sources-capture">
      <h2 id="sources-capture">{here ? 'This computer' : 'The computer running Audio Ninja'}</h2>
      {system.data && (
        <>
          {system.data.available && (
            <button
              type="button"
              className="button button--strong"
              disabled={!live}
              onClick={() => {
                play('system', 'the computer’s sound');
              }}
            >
              Play the computer’s sound
            </button>
          )}
          <p className="sources__hint">{system.data.guidance}</p>
        </>
      )}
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
            <label htmlFor={id}>Input</label>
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
          {noise ? (
            <div className="sources__field">
              <label htmlFor={`${id}-noise`}>Reduce background noise</label>
              <select
                id={`${id}-noise`}
                value={noise}
                disabled={!live || act.busy}
                aria-describedby={`${id}-noise-hint`}
                onChange={(event) => {
                  reduceNoise(event.target.value as Schemas['NoiseReduction']);
                }}
              >
                {Object.entries(NOISE_REDUCTION).map(([level, { label }]) => (
                  <option key={level} value={level}>
                    {label}
                  </option>
                ))}
              </select>
              <p className="sources__hint" id={`${id}-noise-hint`}>
                {NOISE_REDUCTION[noise].hint}
              </p>
            </div>
          ) : null}
          <button
            type="button"
            className="button"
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
    </section>
  );
}
