import { useId } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { canCarrySpeakers, outputName } from '../../room/wiring';
import { href } from '../../shell/router';
import { useAction } from '../room/useAction';
import { useRead } from '../room/useRead';
import { listNames } from '../room/words';
import { Section } from './parts';

const readInputs = (api: ApiClient) => api.get('/input/devices');

/** The output everything plays on unless speakers are wired one by one, and the inputs there are. */
export function OutputsSection() {
  const store = useDaemonStore();
  const id = useId();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const sinks = useDaemonState((s) => s.sinkList?.sinks);
  const problem = useDaemonState((s) => s.problems.sinkList);
  const chosen = useDaemonState((s) => s.sinks?.default_sink ?? null);
  const manual = useDaemonState((s) => s.speakers?.routing_mode === 'manual');
  const inputs = useRead(readInputs);
  const action = useAction();
  const able = sinks?.filter(canCarrySpeakers) ?? [];

  return (
    <Section name="outputs" title="Outputs and inputs" action={action}>
      {!sinks ? (
        problem ? (
          <p>The outputs can’t be read: {problem.message}.</p>
        ) : null
      ) : able.length === 0 ? (
        <p>No output found. Connect one, then look again.</p>
      ) : (
        <div className="settings__field">
          <label htmlFor={`${id}-output`}>Default output</label>
          <select
            id={`${id}-output`}
            value={chosen ?? ''}
            disabled={!live || action.busy}
            aria-describedby={`${id}-hint`}
            onChange={(event) => {
              const sink_id = event.target.value;
              void action.run('change the output', () =>
                store.api.post('/sinks/default', { body: { sink_id } }),
              );
            }}
          >
            {able.some((s) => s.id === chosen) ? null : (
              <option value={chosen ?? ''}>
                {chosen === null ? 'None' : `${chosen.replace(/^[a-z0-9]+:/, '')}, not found`}
              </option>
            )}
            {able.map((sink) => {
              const { text, trouble } = outputName(sink);
              return (
                <option key={sink.id} value={sink.id}>
                  {trouble ? `${text}, ${trouble}` : text}
                </option>
              );
            })}
          </select>
          <p id={`${id}-hint`} className="settings__hint">
            {manual ? (
              <>
                Not used now: each speaker has an output of its own in{' '}
                <a href={href('room')}>Room</a>.
              </>
            ) : (
              <>
                Your speakers share its channels. To use several outputs, wire them in{' '}
                <a href={href('room')}>Room</a>.
              </>
            )}
          </p>
        </div>
      )}
      {inputs.data ? (
        <p>
          {inputs.data.length
            ? `Inputs found: ${listNames(
                inputs.data.map((d) => d.name),
                6,
              )}.`
            : 'No microphone or line input found.'}
        </p>
      ) : null}
      <button
        type="button"
        className="button"
        disabled={!live || action.busy}
        onClick={() =>
          void action.run('look for outputs', async () => {
            await Promise.all([store.refresh('sinkList'), inputs.reload()]);
          })
        }
      >
        Look again
      </button>
    </Section>
  );
}
