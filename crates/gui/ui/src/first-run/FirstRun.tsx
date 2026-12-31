import { useEffect } from 'react';

import { useDaemonState, useDaemonStore } from '../api';
import { Connect } from '../daemons/Connect';
import { LiveRoomPlan } from '../room/LiveRoomPlan';
import { ConnectionBanner } from '../shell/ConnectionBanner';
import { href, navigate, useRoute } from '../shell/router';
import { browserStorage } from '../storage';
import { ListenStep } from './ListenStep';
import { SpeakersStep } from './SpeakersStep';
import { Step } from './Step';
import { saveSeen } from './seen';
import './first-run.css';

const STEPS = [
  { id: 'connect', label: 'Connect' },
  { id: 'speakers', label: 'Speakers' },
  { id: 'listen', label: 'Hear it' },
  { id: 'play', label: 'Play something' },
] as const;
const RETRY_MS = 3_000;
type StepId = (typeof STEPS)[number]['id'];

/**
 * The first setup, at `#/first-run`: find a daemon, choose the speakers, hear them, play
 * something. `App` opens it when it helps; Settings opens it again.
 */
export function FirstRun() {
  const store = useDaemonStore();
  const { rest } = useRoute();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const refused = useDaemonState((s) => s.connection.phase === 'unauthorized');
  const layout = useDaemonState((s) => s.layout);
  const asked = STEPS.find((s) => s.id === rest[0])?.id ?? 'connect';
  const step: StepId = refused ? 'connect' : asked;

  useEffect(() => {
    document.title = 'Set up · Audio Ninja';
  }, []);

  // Someone is starting the daemon right now: don't let them wait for the next try.
  const away = useDaemonState((s) => s.connection.phase === 'retrying');
  const waiting = away && step === 'connect';
  useEffect(() => {
    if (!waiting) return;
    const tries = setInterval(() => {
      store.retryNow();
    }, RETRY_MS);
    return () => {
      clearInterval(tries);
    };
  }, [waiting, store]);

  // Connected: on to the speakers, or into the app when someone has chosen them before.
  const next =
    asked !== 'connect' || !live || layout === undefined
      ? null
      : layout?.speakers.length
        ? href('now-playing')
        : href('first-run', 'speakers');
  useEffect(() => {
    if (next !== null) navigate(next, { replace: true });
  }, [next]);

  const header = (
    <FirstRunHeader
      step={step}
      onSkip={() => {
        saveSeen(browserStorage(), { connected: true, skip: store.daemon.address });
      }}
    />
  );
  if (step === 'connect') {
    // A daemon that starts wanting its code gets a form that says so.
    return (
      <div className="first-run">
        {header}
        <Connect key={String(refused)} firstRun />
      </div>
    );
  }
  return (
    <div className="first-run">
      {header}
      <ConnectionBanner />
      <main className="first-run__content">
        {step === 'speakers' ? <SpeakersStep /> : step === 'listen' ? <ListenStep /> : <PlayStep />}
      </main>
    </div>
  );
}

function FirstRunHeader({ step, onSkip }: { step: StepId; onSkip: () => void }) {
  const { chosen } = useDaemonStore();
  const at = STEPS.findIndex((s) => s.id === step);
  return (
    <header className="first-run__header">
      <p className="app-name">Audio Ninja</p>
      <ol className="first-run__steps" aria-label="Setup steps">
        {STEPS.map(({ id, label }, index) => (
          <li key={id} aria-current={id === step ? 'step' : undefined}>
            {index + 1} {label}
            {index < at ? <span className="visually-hidden">, done</span> : null}
          </li>
        ))}
      </ol>
      {/* Without a daemon there is no app to go on to. */}
      {step === 'play' || !chosen ? null : (
        <a className="button" href={href('now-playing')} onClick={onSkip}>
          Skip setup
        </a>
      )}
    </header>
  );
}

function PlayStep() {
  return (
    <Step
      title="Your speakers are ready"
      intro="Pick a file, a station or a phone to play from. You can change all of this any time: the speakers in Room, the rest in Settings."
      aside={<LiveRoomPlan />}
    >
      <div className="first-run__buttons">
        <a className="button button--main" href={href('sources')}>
          Open Sources
        </a>
        <a className="button" href={href('now-playing')}>
          Go to Now playing
        </a>
      </div>
    </Step>
  );
}
