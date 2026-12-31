import { useEffect } from 'react';
import type { ReactNode } from 'react';

import { phoneApp } from '../phone';
import { DaemonContext } from './DaemonContext';
import type { DaemonStore } from './store';

/** Keeps `store` connected while mounted, and reconnects at once when the network returns. */
export function DaemonProvider({ store, children }: { store: DaemonStore; children: ReactNode }) {
  useEffect(() => {
    store.start();
    const back = () => {
      if (document.visibilityState === 'visible') {
        store.start();
        store.retryNow();
      } else if (phoneApp() && store.getState().connection.phase !== 'unauthorized') {
        // The controls in the notifications keep the Android app running, with a connection of
        // their own. This one would only cost battery. Someone who looks up the code in another
        // app still finds the question for it.
        store.stop();
      }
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
