import { useEffect } from 'react';

import { useDaemonState, useDaemonStore } from './api';
import { Connect } from './daemons/Connect';
import { FirstRun } from './first-run/FirstRun';
import { loadSeen, saveSeen } from './first-run/seen';
import { phoneApp } from './phone';
import { Shell } from './shell/Shell';
import { href, navigate, useRoute } from './shell/router';
import { SpeakerScreen } from './spare-phone/SpeakerScreen';
import { useStay } from './spare-phone/stay';
import { browserStorage } from './storage';

/** On a spare phone that stays a speaker, only that; otherwise everything. */
export function App() {
  return useStay() ? <SpeakerScreen /> : <Views />;
}

/**
 * The pairing screen while the daemon wants its code or someone adds one; the first setup while
 * it helps; else the shell.
 */
function Views() {
  const locked = useDaemonState((s) => s.connection.phase === 'unauthorized');
  // Only on a phone, which has no daemon of its own.
  const { chosen } = useDaemonStore();
  const { view, rest } = useRoute();
  useFirstRun(view === 'now-playing');
  // Android asks by itself only what it hasn't asked before.
  useEffect(() => {
    const phone = phoneApp();
    if (phone?.network() === 'blocked') phone.allowNetwork();
  }, []);
  if (view === 'first-run' || !chosen) return <FirstRun />;
  if (locked || view === 'connect') return <Connect />;
  return <Shell route={{ view, rest }} />;
}

/**
 * Opens the first setup from the home view, and only from there: when the daemon has no speaker
 * layout yet, or when this device has never reached a daemon and doesn't now.
 */
function useFirstRun(home: boolean) {
  const store = useDaemonStore();
  const phase = useDaemonState((s) => s.connection.phase);
  const bare = useDaemonState((s) => s.layout === null);

  useEffect(() => {
    if (phase === 'live') saveSeen(browserStorage(), { connected: true });
    if (!home) return;
    const { connected, skipped } = loadSeen(browserStorage());
    const helps =
      phase === 'live'
        ? bare && !skipped.includes(store.daemon.address)
        : phase === 'retrying' && !connected;
    if (helps) navigate(href('first-run'), { replace: true });
  }, [home, phase, bare, store]);
}
