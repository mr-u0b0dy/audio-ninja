import { useEffect, useRef } from 'react';

import { useDaemonState, useDaemonStore } from '../api';
import type { Schemas } from '../api';
import { EmptyState } from '../components/EmptyState';
import { ErrorBanner } from '../components/ErrorBanner';
import { RoomPlan } from '../room/RoomPlan';
import { useSpeakerLevels } from '../room/levels';
import { outputName } from '../room/wiring';
import { href } from '../shell/router';
import { useAction } from '../views/room/useAction';
import { Step } from './Step';
import { swapRoutes } from './choices';

/** A tone on each speaker, and the way to put right two that are swapped. */
export function ListenStep() {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const layout = useDaemonState((s) => s.layout);
  const sinks = useDaemonState((s) => s.sinkList?.sinks);
  const tone = useDaemonState((s) => s.speakers?.test_tone ?? null);
  const manual = useDaemonState((s) => s.speakers?.routing_mode === 'manual');
  const routes = useDaemonState((s) => s.speakers?.routes);
  const levels = useSpeakerLevels();
  const { busy, problem, run, dismiss } = useAction();
  const testing = useRef(false);

  // A test tone has no end of its own; whoever leaves wouldn't know where to stop it.
  useEffect(
    () => () => {
      if (!testing.current) return;
      store.api.post('/routing/test-tone', { body: { speaker_id: null } }).catch(() => undefined);
    },
    [store],
  );

  if (!layout?.speakers.length) {
    return layout === undefined ? null : (
      <EmptyState
        title="No speakers yet"
        action={
          <a className="button button--main" href={href('first-run', 'speakers')}>
            Choose your speakers
          </a>
        }
      />
    );
  }

  const test = (speaker_id: string | null) =>
    void run(speaker_id === null ? 'stop the tone' : 'play the tone', async () => {
      testing.current = speaker_id !== null;
      await store.api.post('/routing/test-tone', { body: { speaker_id } });
    });

  const move = (speakerId: string, to: Schemas['Route']) =>
    void run('swap the speakers', async () => {
      // The tone would go on from the wrong place while it changes.
      if (tone !== null) {
        await store.api.post('/routing/test-tone', { body: { speaker_id: null } });
      }
      await store.api.post('/routing', {
        body: { routes: swapRoutes(routes ?? [], speakerId, to) },
      });
    });

  const placeName = ({ sink_id, channel }: Schemas['Route']) => {
    const sink = sinks?.find((s) => s.id === sink_id);
    // Its own name first: a narrow list cuts the end off.
    const name = sink ? outputName(sink).text.split(' · ').reverse().join(' · ') : sink_id;
    return (sink?.capabilities.max_channels ?? 1) > 1 ? `${name}, channel ${channel + 1}` : name;
  };
  const places = manual ? (routes ?? []) : [];
  const enabled = live && !busy;

  return (
    <Step
      title="Does the sound come from the right place?"
      intro="Play a tone on each speaker. Start with the volume of your amplifier low."
      aside={<RoomPlan layout={layout} levels={levels} selected={tone} />}
    >
      {problem ? <ErrorBanner onDismiss={dismiss}>{problem}</ErrorBanner> : null}
      <ul className="first-run__speakers" aria-label="Your speakers">
        {layout.speakers.map(({ id, name }) => {
          const route = places.find((r) => r.speaker_id === id);
          const playing = tone === id;
          return (
            <li key={id}>
              <span className="first-run__name">{name}</span>
              {route ? (
                <select
                  aria-label={`Where ${name} plays`}
                  value={places.indexOf(route)}
                  disabled={!enabled}
                  onChange={(event) => {
                    const to = places[Number(event.target.value)];
                    if (to) move(id, to);
                  }}
                >
                  {places.map((place, index) => (
                    <option key={`${place.sink_id} ${place.channel}`} value={index}>
                      {placeName(place)}
                    </option>
                  ))}
                </select>
              ) : null}
              <button
                type="button"
                className="button"
                aria-label={`${playing ? 'Stop' : 'Test'} ${name}`}
                disabled={!enabled}
                onClick={() => {
                  test(playing ? null : id);
                }}
              >
                {playing ? 'Stop' : 'Test'}
              </button>
            </li>
          );
        })}
      </ul>
      <p className="first-run__detail">
        {places.length
          ? 'If a tone comes from another speaker, choose where it should play: the two swap places.'
          : 'If a tone comes from another speaker, swap the cables, or change its channel in Room.'}
      </p>
      <h2>Fine-tune it later</h2>
      <p className="first-run__detail">
        With a microphone, Audio Ninja can measure the level and delay of each speaker. That isn’t
        part of this app yet; it will be under Calibrate. Until then, set them by ear in Room.
      </p>
      <div className="first-run__buttons">
        <a className="button button--main" href={href('first-run', 'play')}>
          Continue
        </a>
        <a className="button" href={href('first-run', 'speakers')}>
          Back
        </a>
      </div>
    </Step>
  );
}
