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
import { Steps } from './calibrate/Steps';
import { useAction } from './room/useAction';
import './calibrate/calibrate.css';

/** Measure each speaker from your seat, look at the result, and use it. */
export function Calibrate() {
  const store = useDaemonStore();
  const layout = useDaemonState((s) => s.layout);
  const problem = useDaemonState((s) => s.problems.layout);
  const status = useDaemonState((s) => s.calibration);
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const action = useAction();
  /** The finished run that "Measure again" put aside. */
  const [aside, setAside] = useState<RunStatus | null>(null);
  const content = useRef<HTMLDivElement>(null);

  const speakers = layout?.speakers ?? [];
  const screen = !status
    ? null
    : status.running
      ? 'measuring'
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
          status.running ? (
            <button
              type="button"
              className="button"
              disabled={!live || action.busy || allPlayed(status)}
              onClick={() =>
                void action.run('stop the measurement', () => store.api.post('/calibration/cancel'))
              }
            >
              Cancel
            </button>
          ) : null
        }
      >
        <Steps
          now={screen === 'measuring' ? 1 : screen === 'review' ? (status.applied ? 4 : 2) : 0}
        />
        <div ref={content} className="calibrate" tabIndex={-1}>
          {screen === 'measuring' ? (
            <Measuring status={status} speakers={speakers} />
          ) : screen === 'review' ? (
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
          ) : (
            <Setup status={status} layout={{ speakers }} disabled={!live} action={action} />
          )}
        </div>
      </View>
    </>
  );
}
