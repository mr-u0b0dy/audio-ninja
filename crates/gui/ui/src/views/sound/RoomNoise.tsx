import { useId, useState } from 'react';

import { useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { Slider } from '../../components/Slider';
import { usePolled } from '../health/usePolled';
import { useRead } from '../room/useRead';
import { formatNumber } from '../room/words';
import type { SoundControls } from './controls';
import { boostOf, microphones, noiseOf } from './noiseWords';

const readRoomNoise = (api: ApiClient) => api.get('/room-noise');
const readInputs = (api: ApiClient) => api.get('/input/devices');
/** No live event says how noisy the room is. */
const LOOK_MS = 1000;

type Change = {
  enabled?: boolean;
  input_device?: string;
  lift?: Schemas['RoomNoiseLift'];
  most_db?: number;
};

/** Playing louder while a microphone hears that the room is noisy. */
export function RoomNoise({ disabled, onProblem }: Pick<SoundControls, 'disabled' | 'onProblem'>) {
  const id = useId();
  const { api } = useDaemonStore();
  const { data, reload } = usePolled(readRoomNoise, LOOK_MS);
  const inputs = useRead(readInputs);
  // What was changed and the daemon hasn't said yet, so that a slider doesn't jump back.
  const [asked, setAsked] = useState<Change>({});
  if (!data) return null;
  const noise = { ...data, ...asked };
  const chosen = noise.input_device ?? '';

  const change = (body: Change) => {
    onProblem(null);
    const all = { ...asked, ...body };
    setAsked(all);
    api
      .post('/room-noise', { body })
      .then(reload, (error: unknown) => {
        const why = error instanceof Error ? error.message : 'something went wrong';
        onProblem(`Couldn’t change how room noise is handled: ${why}`);
      })
      .finally(() => {
        setAsked((now) => (now === all ? {} : now));
      });
  };

  return (
    <section className="sound-section" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>Room noise</h2>
      <label className="sound-check">
        <input
          type="checkbox"
          checked={noise.enabled}
          disabled={disabled}
          aria-describedby={`${id}-text`}
          onChange={(event) => {
            change({ enabled: event.target.checked });
          }}
        />
        Keep it audible over room noise
      </label>
      <p id={`${id}-text`} className="sound-hint">
        A microphone in the room hears when a fan or a dishwasher runs, and everything plays a
        little louder until it stops. It listens only while something plays, and no sound is kept.
        {noise.enabled ? '' : ' Turn it on while the room is quiet.'}
      </p>
      {noise.enabled ? (
        <>
          <div className="sound-noise">
            <div className="sound-field">
              <label htmlFor={`${id}-mic`}>Microphone</label>
              <select
                id={`${id}-mic`}
                value={chosen}
                disabled={disabled}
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
            <div className="sound-field">
              <label htmlFor={`${id}-lift`}>What gets louder</label>
              <select
                id={`${id}-lift`}
                value={noise.lift}
                disabled={disabled}
                onChange={(event) => {
                  change({ lift: event.target.value === 'voices' ? 'voices' : 'everything' });
                }}
              >
                <option value="everything">Everything</option>
                <option value="voices">Only voices</option>
              </select>
            </div>
            <Slider
              label="At most"
              text={`${formatNumber(noise.most_db, Number.isInteger(noise.most_db) ? 0 : 1)} dB louder`}
              value={noise.most_db}
              min={3}
              max={12}
              disabled={disabled}
              onChange={(most_db) => {
                change({ most_db });
              }}
            />
          </div>
          <dl className="sound-noise tabular">
            <div>
              <dt className="sound-hint">Room noise now</dt>
              <dd>{noiseOf(noise.status)}</dd>
            </div>
            <div>
              <dt className="sound-hint">Playing</dt>
              <dd>{boostOf(noise.status)}</dd>
            </div>
          </dl>
          {noise.status.problem ? (
            <p className="sound-noise__problem" role="status">
              It can’t do this now: {noise.status.problem}.
            </p>
          ) : null}
        </>
      ) : null}
    </section>
  );
}
