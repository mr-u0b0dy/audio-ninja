import { useCallback, useEffect, useRef, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../api';
import type { Processing } from './settings';

/** After the last change is answered, how long until the controls follow the daemon again. */
const SETTLE_MS = 500;

export interface ProcessingControl {
  /** As asked for while a change is under way; undefined until the daemon has said. */
  settings: Processing | undefined;
  change: (part: Partial<Processing>) => void;
}

/**
 * The sound settings. A dragged slider makes many changes: one request runs at a time, and the
 * newest values go next, on top of what the daemon has (`POST /processing` replaces everything).
 */
export function useProcessing(onProblem: (problem: string | null) => void): ProcessingControl {
  const store = useDaemonStore();
  const actual = useDaemonState((s) => s.config?.processing);
  const [wanted, setWanted] = useState<Partial<Processing>>({});
  /** All that was asked for since the controls last followed the daemon. */
  const asked = useRef<Partial<Processing>>({});
  const again = useRef(false);
  const sending = useRef(false);
  const settle = useRef<ReturnType<typeof setTimeout>>(undefined);

  const follow = useCallback(() => {
    asked.current = {};
    setWanted({});
  }, []);

  useEffect(
    () => () => {
      clearTimeout(settle.current);
    },
    [],
  );

  const send = useCallback(async () => {
    sending.current = true;
    try {
      while (again.current) {
        again.current = false;
        const processing = store.getState().config?.processing;
        if (!processing) break;
        await store.api.post('/processing', { body: { ...processing, ...asked.current } });
      }
      settle.current = setTimeout(follow, SETTLE_MS);
    } catch (error) {
      again.current = false;
      follow();
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      onProblem(`Couldn't change the sound: ${why}`);
    }
    sending.current = false;
  }, [store, onProblem, follow]);

  const change = useCallback(
    (part: Partial<Processing>) => {
      clearTimeout(settle.current);
      asked.current = { ...asked.current, ...part };
      setWanted(asked.current);
      onProblem(null);
      again.current = true;
      if (!sending.current) void send();
    },
    [send, onProblem],
  );

  return { settings: actual && { ...actual, ...wanted }, change };
}
