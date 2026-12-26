import { useCallback, useEffect, useRef, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';

export interface Read<T> {
  /** Undefined until read; the last good answer stays when a later read fails. */
  data: T | undefined;
  problem: ApiError | null;
  /** Read again; resolves when `data` is current. */
  reload: () => Promise<void>;
}

/**
 * Something the live state doesn't carry, read over HTTP: when the component appears, after a
 * reconnect, and when `follows` changes. Pass a `read` that stays the same between renders.
 */
export function useRead<T>(read: (api: ApiClient) => Promise<T>, follows?: unknown): Read<T> {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [data, setData] = useState<T>();
  const [problem, setProblem] = useState<ApiError | null>(null);
  const latest = useRef(0);

  const reload = useCallback(() => {
    const turn = ++latest.current;
    return read(store.api).then(
      (answer) => {
        if (turn !== latest.current) return;
        setData(answer);
        setProblem(null);
      },
      (error: unknown) => {
        if (!(error instanceof ApiError)) throw error;
        if (turn === latest.current) setProblem(error);
      },
    );
  }, [read, store]);

  const key = JSON.stringify(follows);
  useEffect(() => {
    // `key` isn't used here: its change is the reason to read again.
    if (live && key !== '') void reload();
  }, [live, key, reload]);

  return { data, problem, reload };
}
