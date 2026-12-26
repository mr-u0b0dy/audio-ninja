import { useId, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../api';
import type { ApiClient, Schemas } from '../api';
import { EmptyState } from '../components/EmptyState';
import { ErrorBanner } from '../components/ErrorBanner';
import { RoomPlan } from '../room/RoomPlan';
import { href, navigate } from '../shell/router';
import { useAction } from '../views/room/useAction';
import { useRead } from '../views/room/useRead';
import { Step } from './Step';
import { fitting, outputChoices, routesFor, suggest } from './choices';

const readPresets = (api: ApiClient) => api.get('/layouts/presets');

/** Which output, and which layout on it. */
export function SpeakersStep() {
  const store = useDaemonStore();
  const id = useId();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const sinks = useDaemonState((s) => s.sinkList?.sinks);
  const sinksProblem = useDaemonState((s) => s.problems.sinkList);
  const defaultSink = useDaemonState((s) => s.sinks?.default_sink);
  const listeners = useDaemonState((s) => s.sinks?.listeners);
  const replaces = useDaemonState((s) => Boolean(s.layout?.speakers.length));
  const presets = useRead(readPresets);
  const { busy, problem, run, dismiss } = useAction();
  const [outputId, setOutputId] = useState<string | null>(null);
  const [presetId, setPresetId] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);

  const title = 'Where should the sound come out?';
  const intro =
    'Pick what’s connected now. You can add network speakers and fine-tune positions later, in Room.';

  const failed = (!sinks && sinksProblem) || (!presets.data && presets.problem) || null;
  const again = (
    <button
      type="button"
      className="button"
      disabled={!live}
      onClick={() => {
        void store.refresh('sinkList');
        void presets.reload();
      }}
    >
      {failed ? 'Try again' : 'Look again'}
    </button>
  );
  if (failed) {
    return (
      <Step title={title} intro={intro}>
        <EmptyState title="Can't read what is connected" action={again}>
          {failed.message}.
        </EmptyState>
      </Step>
    );
  }
  if (!sinks || !presets.data) return <Step title={title} intro={intro} children={null} />;

  const choices = outputChoices(sinks, listeners);
  const output =
    choices.find((c) => c.id === outputId) ??
    choices.find((c) => c.id === defaultSink) ??
    choices[0];
  if (!output) {
    return (
      <Step title={title} intro={intro}>
        <EmptyState title="Nothing to play on yet" action={again}>
          Connect an output to the computer Audio Ninja runs on, or start a network speaker.
        </EmptyState>
      </Step>
    );
  }

  const all = presets.data.presets;
  const fits = fitting(all, output);
  const preset = fits.find((p) => p.id === presetId) ?? suggest(all, output);

  const apply = async (chosen: Schemas['LayoutPreset']) => {
    const worked = await run('set up the speakers', async () => {
      const { sink } = output;
      if (sink && sink.id !== defaultSink) {
        await store.api.post('/sinks/default', { body: { sink_id: sink.id } });
      }
      await store.api.post('/layout', { body: { preset: chosen.id } });
      await store.api.post('/routing', { body: { routes: routesFor(chosen, output) } });
      await store.refresh('layout');
    });
    if (worked) navigate(href('first-run', 'listen'));
  };

  // A preset can be in several groups; the first is enough here.
  const groups = presets.data.groups
    .map((group) => ({ ...group, presets: fits.filter((p) => p.groups[0] === group.id) }))
    .filter((group) => group.presets.length);

  return (
    <Step
      title={title}
      intro={intro}
      aside={
        preset ? (
          <>
            <RoomPlan layout={preset} />
            <p className="first-run__caption">
              {preset.name} on {output.name} · you can change this any time
            </p>
          </>
        ) : null
      }
    >
      {problem ? <ErrorBanner onDismiss={dismiss}>{problem}</ErrorBanner> : null}
      {/* WebKit counts the legend's height twice where a fieldset is a flex item itself. */}
      <div>
        <fieldset className="first-run__outputs">
          <legend>Found on this computer and network</legend>
          {choices.map((choice) => (
            <label key={choice.id} className="first-run__output">
              <input
                type="radio"
                name={`${id}-output`}
                checked={choice === output}
                onChange={() => {
                  setOutputId(choice.id);
                  setPresetId(null);
                }}
              />
              <span>
                <span className="first-run__name">{choice.name}</span>
                <span className="first-run__detail">{choice.detail}</span>
              </span>
            </label>
          ))}
        </fieldset>
      </div>
      {choosing && preset ? (
        <div className="field">
          <label htmlFor={`${id}-layout`}>Layout</label>
          <select
            id={`${id}-layout`}
            value={preset.id}
            onChange={(event) => {
              setPresetId(event.target.value);
            }}
          >
            {groups.map((group) => (
              <optgroup key={group.id} label={group.name}>
                {group.presets.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}, {p.speakers.length} speaker{p.speakers.length === 1 ? '' : 's'}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
          <p className="field__hint">
            These fit {output.name}. For more speakers than it has channels, add outputs in Room
            later.
          </p>
        </div>
      ) : null}
      {replaces ? (
        <p className="first-run__detail">
          This replaces the speakers and the wiring in use now. Saved layouts stay.
        </p>
      ) : null}
      <div className="first-run__buttons">
        <button
          type="button"
          className="button button--main"
          disabled={!live || busy || !preset}
          onClick={() => {
            if (preset) void apply(preset);
          }}
        >
          {preset ? `Continue with ${preset.name}` : 'Continue'}
        </button>
        {choosing || fits.length < 2 ? null : (
          <button
            type="button"
            className="button"
            onClick={() => {
              setChoosing(true);
            }}
          >
            Choose another layout
          </button>
        )}
      </div>
    </Step>
  );
}
