import { useEffect } from 'react';
import type { ReactNode } from 'react';

import { DaemonContext } from './DaemonContext';
import type { DaemonStore } from './store';

/** Keeps `store` connected while mounted, and reconnects at once when the network returns. */
export function DaemonProvider({ store, children }: { store: DaemonStore; children: ReactNode }) {
  useEffect(() => {
    store.start();
    const back = () => {
      if (document.visibilityState === 'visible') store.retryNow();
    };
    window.addEventListener('online', back);
    // Phones and laptops pause timers while hidden, so a retry may be long overdue.
    document.addEventListener('visibilitychange', back);
    return () => {
      window.removeEventListener('online', back);
      document.removeEventListener('visibilitychange', back);
      store.stop();
    };
  }, [store]);

  return <DaemonContext.Provider value={store}>{children}</DaemonContext.Provider>;
}
