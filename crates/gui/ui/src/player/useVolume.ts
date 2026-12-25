import { useCallback, useEffect, useRef, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../api';

/** After the last change is answered, how long until the slider follows the daemon again. */
const SETTLE_MS = 500;

export interface Volume {
  /** Undefined until the daemon has said. */
  db: number | undefined;
  set: (db: number) => void;
}

/**
 * The volume, shown as asked for while it is being dragged. A drag makes many changes: one
 * request runs at a time, and the newest value goes next.
 */
export function useVolume(onProblem: (problem: string | null) => void): Volume {
  const store = useDaemonStore();
  const actual = useDaemonState((s) => s.config?.processing.volume_db);
  const [wanted, setWanted] = useState<number | null>(null);
  const next = useRef<number | null>(null);
  const sending = useRef(false);
  const settle = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(
    () => () => {
      clearTimeout(settle.current);
    },
    [],
  );

  const send = useCallback(async () => {
    sending.current = true;
    clearTimeout(settle.current);
    try {
      while (next.current !== null) {
        const volume_db = next.current;
        next.current = null;
        const processing = store.getState().config?.processing;
        // `POST /processing` replaces everything: without the rest it would reset the rest.
        if (!processing) break;
        await store.api.post('/processing', { body: { ...processing, volume_db } });
      }
    } catch (error) {
      next.current = null;
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      onProblem(`Couldn't change the volume: ${why}`);
    }
    sending.current = false;
    settle.current = setTimeout(() => {
      setWanted(null);
    }, SETTLE_MS);
  }, [store, onProblem]);

  const set = useCallback(
    (db: number) => {
      setWanted(db);
      onProblem(null);
      next.current = db;
      if (!sending.current) void send();
    },
    [send, onProblem],
  );

  return { db: wanted ?? actual, set };
}
