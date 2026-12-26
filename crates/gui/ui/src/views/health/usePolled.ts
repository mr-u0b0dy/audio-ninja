import { useEffect } from 'react';

import type { ApiClient } from '../../api';
import { useRead } from '../room/useRead';
import type { Read } from '../room/useRead';

/**
 * Something that changes all the time and that no live event carries, read again and again while a
 * component shows it and the window can be seen.
 */
export function usePolled<T>(read: (api: ApiClient) => Promise<T>, everyMs: number): Read<T> {
  const polled = useRead(read);
  const { reload } = polled;
  useEffect(() => {
    let wait: ReturnType<typeof setTimeout>;
    let stopped = false;
    // One at a time: a slow daemon isn't asked again before it has answered.
    const next = () => {
      wait = setTimeout(() => {
        const read = document.hidden ? Promise.resolve() : reload();
        void read.finally(() => {
          if (!stopped) next();
        });
      }, everyMs);
    };
    next();
    return () => {
      stopped = true;
      clearTimeout(wait);
    };
  }, [reload, everyMs]);
  return polled;
}
