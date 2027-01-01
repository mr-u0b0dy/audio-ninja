import { useId, useState } from 'react';

import { useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { usePolled } from '../health/usePolled';
import { useRead } from '../room/useRead';
import type { SoundControls } from './controls';
import { humOf, tonesOf } from './humWords';
import { microphones } from './noiseWords';

const readAntiNoise = (api: ApiClient) => api.get('/anti-noise');
const readInputs = (api: ApiClient) => api.get('/input/devices');
/** No live event says how the hum is. */
const LOOK_MS = 1000;

type Props = Pick<SoundControls, 'disabled' | 'onProblem'>;

/** Only in builds that have it, which the downloads aren't. */
export function AntiNoise(props: Props) {
  const { data } = useRead(readAntiNoise);
  return data?.available ? <Hum first={data} {...props} /> : null;
}

/** Playing the opposite of a steady low hum. */
function Hum({ first, disabled, onProblem }: Props & { first: Schemas['AntiNoise'] }) {
  const id = useId();
  const { api } = useDaemonStore();
  const { data, reload } = usePolled(readAntiNoise, LOOK_MS);
  const inputs = useRead(readInputs);
  const [busy, setBusy] = useState(false);
  const hum = data ?? first;
  const chosen = hum.input_device ?? '';
  const { stopped } = hum.status;
  const off = disabled || busy;

  const change = (body: { enabled?: boolean; input_device?: string }) => {
    onProblem(null);
    setBusy(true);
    api
      .post('/anti-noise', { body })
      .then(reload, (error: unknown) => {
        const why = error instanceof Error ? error.message : 'something went wrong';
        onProblem(`Couldn’t change what is done about the hum: ${why}`);
      })
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <section className="sound-section" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>Hum at your seat (experimental)</h2>
      <label className="sound-check">
        <input
          type="checkbox"
          checked={hum.enabled}
          disabled={off}
          aria-describedby={`${id}-text`}
          onChange={(event) => {
            change({ enabled: event.target.checked });
          }}
        />
        Play the opposite of a steady low hum
      </label>
      <p id={`${id}-text`} className="sound-hint">
        For a fridge, a fan or a transformer, and only while nothing plays. It can get quieter about
        a head’s width around a microphone at your seat, and louder elsewhere in the room. It does
        nothing about voices, traffic or anything above 200 Hz. Nobody has tried it in a real room
        yet. It is off again when Audio Ninja starts anew.
      </p>
      <div className="sound-noise">
        <div className="sound-field">
          <label htmlFor={`${id}-mic`}>Microphone at your seat</label>
          <select
            id={`${id}-mic`}
            value={chosen}
            disabled={off}
            onChange={(event) => {
              change({ input_device: event.target.value });
            }}
          >
            <option value="">The computer’s default</option>
            {microphones(inputs.data ?? [], chosen).map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </div>
      </div>
      {hum.enabled ? (
        <dl className="sound-noise tabular">
          <div>
            <dt className="sound-hint">Now</dt>
            <dd>{humOf(hum.status)}</dd>
          </div>
          <div>
            <dt className="sound-hint">At the microphone</dt>
            <dd>{tonesOf(hum.status)}</dd>
          </div>
        </dl>
      ) : null}
      {hum.enabled && stopped ? (
        <p className="sound-hint" role="status">
          It stopped last because {stopped}.
        </p>
      ) : null}
      {hum.enabled && hum.status.state === 'gave_up' ? (
        <button
          type="button"
          className="button"
          disabled={off}
          onClick={() => {
            change({ enabled: true });
          }}
        >
          Try again
        </button>
      ) : null}
    </section>
  );
}
