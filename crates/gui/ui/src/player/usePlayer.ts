import { useCallback, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../api';
import { describeNowPlaying } from './nowPlaying';
import type { NowPlaying } from './nowPlaying';
import { useVolume } from './useVolume';
import type { Volume } from './useVolume';

export interface Player {
  now: NowPlaying | null;
  playing: boolean;
  /** False while the daemon is away or there is nothing to play. */
  canPlay: boolean;
  toggle: () => void;
  volume: Volume;
  /** Why the last change didn't work, until the next one or `dismiss`. */
  problem: string | null;
  dismiss: () => void;
}

/** What is playing, play and pause, and the volume. */
export function usePlayer(): Player {
  const store = useDaemonStore();
  const transport = useDaemonState((s) => s.transport);
  const queue = useDaemonState((s) => s.queue);
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [problem, setProblem] = useState<string | null>(null);
  const volume = useVolume(setProblem);

  const now = describeNowPlaying(transport, queue);
  const playing = transport?.transport_state === 'Playing';
  const queued = (queue?.items.length ?? 0) > 0;

  const toggle = useCallback(() => {
    setProblem(null);
    const press = playing
      ? store.api.post('/transport/pause')
      : now
        ? store.api.post('/transport/play')
        : store.api.post('/queue/play');
    press.catch((error: unknown) => {
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      setProblem(`Couldn't ${playing ? 'pause' : 'play'}: ${why}`);
    });
  }, [store, playing, now]);

  const dismiss = useCallback(() => {
    setProblem(null);
  }, []);

  const canPlay = live && (now !== null || queued);
  return { now, playing, canPlay, toggle, volume, problem, dismiss };
}
