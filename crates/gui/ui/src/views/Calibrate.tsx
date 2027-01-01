import { useEffect, useRef, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../api';
import { allPlayed, isStale } from '../calibration/run';
import type { RunStatus } from '../calibration/run';
import { EmptyState } from '../components/EmptyState';
import { ErrorBanner } from '../components/ErrorBanner';
import { View } from '../components/View';
import { href } from '../shell/router';
import { Measuring } from './calibrate/Measuring';
import { Review } from './calibrate/Review';
import { Setup } from './calibrate/Setup';
import { Stand } from './calibrate/Stand';
import { Steps } from './calibrate/Steps';
import { useAction } from './room/useAction';
import './calibrate/calibrate.css';

/** Measure each speaker from your seat, look at the result, and use it. */
export function Calibrate() {
  const store = useDaemonStore();
  const layout = useDaemonState((s) => s.layout);
  const problem = useDaemonState((s) => s.problems.layout);
  const status = useDaemonState((s) => s.calibration);
  // An older daemon has none.
  const placement = useDaemonState((s) => s.placement);
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const action = useAction();
  /** The finished run that "Measure again" put aside. */
  const [aside, setAside] = useState<RunStatus | null>(null);
  const content = useRef<HTMLDivElement>(null);

  const speakers = layout?.speakers ?? [];
  /** The run from another place than the seat. */
  const elsewhere = placement?.run.running ? placement.run : null;
  const screen = !status
    ? null
    : status.running
      ? 'measuring'
      : elsewhere
        ? 'elsewhere'
        : status.state === 'done' && aside !== status
          ? 'review'
          : 'setup';

  // The button that was pressed goes away with its screen; the keyboard goes on from the new one.
  const shown = useRef(screen);
  useEffect(() => {
    if (shown.current === screen) return;
    const first = shown.current === null;
    shown.current = screen;
    if (!first && document.activeElement === document.body) content.current?.focus();
  }, [screen]);

  if (!speakers.length) {
    return (
      <View title="Calibrate">
        {problem ? (
          <EmptyState
            title="Can't show the speakers"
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
            Calibration measures the speakers of your layout, so choose one first.
          </EmptyState>
        )}
      </View>
    );
  }
  if (!status) return <View title="Calibrate">{null}</View>;

  const stale = isStale(
    status.results,
    speakers.map((s) => s.id),
  );
  return (
    <>
      {action.problem ? (
        <ErrorBanner onDismiss={action.dismiss}>{action.problem}</ErrorBanner>
      ) : null}
      <View
        title="Calibrate"
        actions={
          status.running || elsewhere ? (
            <button
              type="button"
              className="button"
              disabled={!live || action.busy || allPlayed(elsewhere ?? status)}
              onClick={() =>
                void action.run('stop the measurement', () =>
                  store.api.post(elsewhere ? '/placement/cancel' : '/calibration/cancel'),
                )
              }
            >
              Cancel
            </button>
          ) : null
        }
      >
        <Steps now={screen === 'measuring' ? 1 : screen === 'setup' ? 0 : status.applied ? 4 : 2} />
        <div ref={content} className="calibrate" tabIndex={-1}>
          {screen === 'measuring' ? (
            <Measuring status={status} speakers={speakers} />
          ) : elsewhere ? (
            <Measuring status={elsewhere} speakers={speakers} place={placement?.place ?? 'seat'} />
          ) : screen === 'review' ? (
            <>
              <Review
                key={status.results.map((r) => r.speaker_id).join()}
                status={status}
                speakers={speakers}
                stale={stale}
                disabled={!live}
                action={action}
                onAgain={() => {
                  setAside(status);
                }}
              />
              {placement && layout && !stale ? (
                <Stand
                  placement={placement}
                  layout={layout}
                  input={status.request?.input_device}
                  disabled={!live}
                  action={action}
                />
              ) : null}
            </>
          ) : (
            <Setup status={status} layout={{ speakers }} disabled={!live} action={action} />
          )}
        </div>
      </View>
    </>
  );
}
