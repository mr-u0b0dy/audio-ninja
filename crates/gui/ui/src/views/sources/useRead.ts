import { useCallback, useEffect, useRef, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';

export interface Read<T> {
  /** Undefined until read. The last answer stays while the next is on its way, or if it fails. */
  data: T | undefined;
  problem: ApiError | null;
  again: () => void;
}

/**
 * Something the live state doesn't carry, read over HTTP: when connected, when `read` changes and
 * when `follows` does. `read` must stay the same between renders (`useCallback`).
 */
export function useRead<T>(read: (api: ApiClient) => Promise<T>, follows?: unknown): Read<T> {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [data, setData] = useState<T>();
  const [problem, setProblem] = useState<ApiError | null>(null);
  const turn = useRef(0);

  const again = useCallback(() => {
    const mine = ++turn.current;
    read(store.api).then(
      (answer) => {
        if (mine !== turn.current) return;
        setData(answer);
        setProblem(null);
      },
      (error: unknown) => {
        if (!(error instanceof ApiError)) throw error;
        if (mine === turn.current) setProblem(error);
      },
    );
  }, [read, store]);

  const reason = JSON.stringify(follows) ?? '';
  useEffect(() => {
    if (live) again();
    // `reason` isn't read here: its change is why to read again.
  }, [live, reason, again]);

  return { data, problem, again };
}
