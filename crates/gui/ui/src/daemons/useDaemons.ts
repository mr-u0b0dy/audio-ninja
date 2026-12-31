import { useCallback, useState } from 'react';

import { saveConnection, useDaemonState, useDaemonStore } from '../api';
import type { DaemonConnection } from '../api';
import { browserStorage } from '../storage';
import { forget, loadKnown, remember, saveKnown } from './known';

export interface Daemons {
  known: readonly DaemonConnection[];
  current: DaemonConnection;
  /** Switch to `daemon` and keep it for the next start. */
  use: (daemon: DaemonConnection) => void;
  forget: (address: string) => void;
}

/** The daemon picker's list. One component at a time shows it, so it keeps its own copy. */
export function useDaemons(): Daemons {
  const store = useDaemonStore();
  // `store.daemon` isn't state: this renders again whenever the connection moves on.
  useDaemonState((s) => s.connection);
  const [known, setKnown] = useState(() =>
    loadKnown(browserStorage(), store.chosen ? store.daemon : null),
  );

  const keep = useCallback((next: DaemonConnection[]) => {
    saveKnown(browserStorage(), next);
    setKnown(next);
  }, []);

  return {
    known,
    current: store.daemon,
    use: (daemon) => {
      keep(remember(known, daemon));
      saveConnection(browserStorage(), daemon);
      store.connect(daemon);
    },
    forget: (address) => {
      keep(forget(known, address));
    },
  };
}
