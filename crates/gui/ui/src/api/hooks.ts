import { useCallback, useContext, useEffect, useSyncExternalStore } from 'react';

import type { Schemas } from './client';
import { DaemonContext } from './DaemonContext';
import type { DaemonState, DaemonStore } from './store';

/** For calls (`store.api.post('/transport/play')`) and choosing a daemon (`store.connect`). */
export function useDaemonStore(): DaemonStore {
  const store = useContext(DaemonContext);
  if (!store) {
    throw new Error('Daemon hooks must be used inside <DaemonProvider>');
  }
  return store;
}

/**
 * The part of the daemon's state that `select` picks; renders again only when that part changes.
 * Pick a slice or a plain value from one (`(s) => s.transport?.file`): an object made in
 * `select` is new every time and would render forever.
 */
export function useDaemonState<T>(select: (state: DaemonState) => T): T {
  const store = useDaemonStore();
  const snapshot = useCallback(() => select(store.getState()), [store, select]);
  return useSyncExternalStore(store.subscribe, snapshot);
}

const selectMeters = (state: DaemonState) => state.meters;

/**
 * Levels, about 10 times a second. The daemon sends them only while a component uses this.
 * `active: false` turns them off without unmounting, such as while nothing plays.
 */
export function useMeters(active = true): Schemas['AudioLevels'] | undefined {
  const store = useDaemonStore();
  useEffect(() => (active ? store.watchMeters() : undefined), [store, active]);
  return useDaemonState(selectMeters);
}
