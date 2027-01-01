import { Fragment, useCallback, useEffect, useId, useRef, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { DaemonState } from '../../api';
import { bySpeaker } from '../../battery/battery';
import { useBatteries } from '../../battery/useBatteries';
import { EmptyState } from '../../components/EmptyState';
import { ErrorBanner } from '../../components/ErrorBanner';
import { View } from '../../components/View';
import { RoomPlan } from '../../room/RoomPlan';
import { useSpeakerLevels } from '../../room/levels';
import { wiringOf } from '../../room/wiring';
import type { WiringSource } from '../../room/wiring';
import { href } from '../../shell/router';
import { useLayout } from '../../shell/useLayout';
import { ConfirmButton } from './ConfirmButton';
import { Listeners } from './Listeners';
import { SpeakerTable } from './SpeakerTable';
import { ThisPhone } from './ThisPhone';
import { Zones } from './Zones';
import { useAction } from './useAction';
import { useSavedLayouts } from './useSavedLayouts';
import { describePlace, listNames } from './words';
import './room.css';

/** The speakers, what each is wired to, and the stereo zones. */
export function RoomOverview() {
  const store = useDaemonStore();
  const layout = useDaemonState((s) => s.layout);
  const problem = useDaemonState((s) => s.problems.layout);

  if (!layout?.speakers.length) {
    return (
      <View title="Room">
        {problem ? (
          <EmptyState
            title="Can't show the room"
            action={
              <button type="button" className="button" onClick={() => void store.refresh('layout')}>
                Try again
              </button>
            }
          >
            {problem.message}.
          </EmptyState>
        ) : layout === undefined ? null : (
          <EmptyState
            title="No speakers yet"
            action={
              <a className="button button--main" href={href('room', 'edit')}>
                Choose a layout
              </a>
            }
          >
            Start from a ready-made layout, or place your own speakers.
          </EmptyState>
        )}
      </View>
    );
  }
  return <Overview layout={layout} />;
}

function Overview({ layout }: { layout: NonNullable<DaemonState['layout']> }) {
  const store = useDaemonStore();
  const phone = useLayout() === 'phone';
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const events = useDaemonState((s) => s.speakers);
  const sinkList = useDaemonState((s) => s.sinkList);
  const sinksProblem = useDaemonState((s) => s.problems.sinkList);
  const active = useDaemonState((s) => s.sinks?.active);
  const listeners = useDaemonState((s) => s.sinks?.listeners);
  const defaultSink = useDaemonState((s) => s.sinks?.default_sink ?? null);
  const storedRoutes = useDaemonState((s) => s.config?.stored?.config?.routes);
  const playing = useDaemonState((s) => s.transport?.transport_state === 'Playing');
  const levels = useSpeakerLevels();
  const allBatteries = useBatteries();
  const action = useAction();
  const { run, fail, dismiss } = action;
  const [selected, setSelected] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const testing = useRef(false);

  const speaker = layout.speakers.find((s) => s.id === selected);
  const tone = events?.test_tone ?? null;
  const source: WiringSource | null =
    events && sinkList
      ? {
          layout,
          speakers: events,
          storedRoutes,
          sinks: sinkList.sinks,
          defaultSink,
          active: active ?? [],
          listeners,
        }
      : null;
  const wiring = source && wiringOf(source);
  const batteries = source && wiring ? bySpeaker(source, wiring, allBatteries) : undefined;

  // A test tone has no end of its own; whoever leaves wouldn't know where to stop it.
  useEffect(
    () => () => {
      if (!testing.current) return;
      store.api.post('/routing/test-tone', { body: { speaker_id: null } }).catch(() => undefined);
    },
    [store],
  );

  const test = useCallback(
    (id: string | null) => {
      if (id !== null && playing) {
        fail('Pause the music first, then test a speaker.');
        return;
      }
      void run(id === null ? 'stop the test tone' : 'play the test tone', async () => {
        await store.api.post('/routing/test-tone', { body: { speaker_id: id } });
        testing.current = id !== null;
      });
    },
    [store, run, fail, playing],
  );

  const plan = (
    <div key="plan" className="room-overview__plan">
      <RoomPlan
        layout={layout}
        levels={levels}
        batteries={batteries}
        selected={selected}
        tag={speaker && describePlace(speaker)}
        onSelect={(id) => {
          setSelected(id === selected ? null : id);
        }}
      />
      <p className="room-hint">
        {phone && speaker ? `${describePlace(speaker)}. ` : null}
        To move a speaker, <a href={href('room', 'edit')}>edit the layout</a>.
      </p>
    </div>
  );

  const speakers = (
    <section key="speakers" className="room-overview__speakers" aria-label="Speakers">
      {phone ? <h2>Speakers</h2> : null}
      {source && wiring ? (
        <>
          <SpeakerTable
            layout={layout}
            source={source}
            wiring={wiring}
            levels={levels}
            batteries={batteries}
            selected={selected}
            tone={tone}
            enabled={live && !action.busy}
            action={action}
            onSelect={setSelected}
            onTest={test}
          />
          <div className="room-overview__mode">
            {wiring.mode === 'auto' ? (
              <p className="room-hint">
                {wiring.autoOutput
                  ? `Wired automatically: the speakers share ${wiring.autoOutput}. `
                  : 'Wired automatically, but there is no output to play on. '}
                {wiring.autoOutput && wiring.speakers.some((s) => s.state === 'unwired')
                  ? 'What those without a channel should play goes to the others. '
                  : null}
                Press an output above to wire speakers yourself.
              </p>
            ) : (
              <ConfirmButton
                question={`The speakers will share ${wiring.autoOutput ?? 'the default output'}. The outputs, trims, delays and room correction set here will be gone.`}
                confirm="Wire automatically"
                disabled={!live || action.busy}
                onConfirm={() =>
                  void run('wire the speakers automatically', () =>
                    store.api.post('/routing', { body: { routes: [] } }),
                  )
                }
              >
                Wire automatically
              </ConfirmButton>
            )}
          </div>
        </>
      ) : sinksProblem ? (
        <EmptyState
          title="Can't show the outputs"
          action={
            <button type="button" className="button" onClick={() => void store.refresh('sinkList')}>
              Try again
            </button>
          }
        >
          {sinksProblem.message}.
        </EmptyState>
      ) : null}
    </section>
  );

  const zones = (
    <Fragment key="zones">
      <ThisPhone speakers={layout.speakers} />
      <Zones action={action} />
      <Listeners speakers={layout.speakers} />
    </Fragment>
  );

  return (
    <>
      {action.problem ? <ErrorBanner onDismiss={dismiss}>{action.problem}</ErrorBanner> : null}
      <View
        title="Room"
        actions={
          <>
            <LayoutChoice
              name={layout.name}
              disabled={!live || action.busy}
              onUse={(id) => {
                setNotice(null);
                void run('switch the layout', async () => {
                  const used = await store.api.post('/layouts/{id}/activate', { path: { id } });
                  const silent = (used.needs_wiring ?? []).map(
                    (s) => used.speakers.find((x) => x.id === s)?.name ?? s,
                  );
                  if (silent.length) setNotice(`Not wired yet: ${listNames(silent)}.`);
                  await store.refresh('layout');
                });
              }}
            />
            <a className="button" href={href('room', 'edit')}>
              Edit layout
            </a>
          </>
        }
      >
        <p className="room-notice" role="status">
          {notice}
        </p>
        <div className="room-overview">
          {phone ? (
            [speakers, zones, plan]
          ) : (
            <>
              <div key="room" className="room-overview__room">
                {plan}
                {zones}
              </div>
              {speakers}
            </>
          )}
        </div>
      </View>
    </>
  );
}

function LayoutChoice({
  name,
  disabled,
  onUse,
}: {
  name: string;
  disabled: boolean;
  onUse: (id: string) => void;
}) {
  const id = useId();
  const saved = useSavedLayouts().data;
  const active = useDaemonState((s) => s.speakers?.active_layout ?? null);
  const known = saved?.layouts.some((l) => l.id === active) ?? false;
  return (
    <div className="room-choice">
      <label htmlFor={id}>Layout</label>
      <select
        id={id}
        value={known && active !== null ? active : ''}
        disabled={disabled}
        onChange={(event) => {
          if (event.target.value) onUse(event.target.value);
        }}
      >
        {known ? null : <option value="">{name}</option>}
        {saved?.layouts.map((l) => (
          <option key={l.id} value={l.id}>
            {l.name}
          </option>
        ))}
      </select>
    </div>
  );
}
