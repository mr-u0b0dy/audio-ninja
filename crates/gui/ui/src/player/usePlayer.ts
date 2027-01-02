import { useCallback, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../api';
import { describeNowPlaying } from './nowPlaying';
import type { NowPlaying } from './nowPlaying';
import type { QueueMode } from './QueueModes';
import { useVolume } from './useVolume';
import type { Volume } from './useVolume';

export interface Player {
  now: NowPlaying | null;
  playing: boolean;
  /** False while the daemon is away or there is nothing to play. */
  canPlay: boolean;
  toggle: () => void;
  /** False once stopped, too: there is nothing left to do. */
  canStop: boolean;
  stop: () => void;
  /** Whether the queue has an item to go to. */
  canSkip: { previous: boolean; next: boolean };
  skip: (to: 'previous' | 'next') => void;
  /** Shuffle and repeat. */
  setMode: (mode: QueueMode) => void;
  /** Go to a frame of the file. Resolves once the daemon has answered. */
  seek: (frame: number) => Promise<void>;
  volume: Volume;
  /** Why the last change didn't work, until the next one or `dismiss`. */
  problem: string | null;
  dismiss: () => void;
}

/** What is playing, the transport and the volume. */
export function usePlayer(): Player {
  const store = useDaemonStore();
  const transport = useDaemonState((s) => s.transport);
  const queue = useDaemonState((s) => s.queue);
  const receivers = useDaemonState((s) => s.receivers);
  const nowPlaying = useDaemonState((s) => s.now_playing);
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [problem, setProblem] = useState<string | null>(null);
  const volume = useVolume(setProblem);

  const now = describeNowPlaying(transport, queue, receivers, nowPlaying);
  const playing = transport?.transport_state === 'Playing';
  const queued = (queue?.items.length ?? 0) > 0;

  const run = useCallback(async (what: string, call: Promise<unknown>) => {
    setProblem(null);
    try {
      await call;
    } catch (error) {
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      setProblem(`Couldn't ${what}: ${why}`);
    }
  }, []);

  const toggle = useCallback(() => {
    if (playing) void run('pause', store.api.post('/transport/pause'));
    else void run('play', store.api.post(now ? '/transport/play' : '/queue/play'));
  }, [run, store, playing, now]);

  const stop = useCallback(() => {
    void run('stop', store.api.post('/transport/stop'));
  }, [run, store]);

  const skip = useCallback(
    (to: 'previous' | 'next') => {
      if (to === 'next') void run('play the next one', store.api.post('/queue/next'));
      else void run('play the previous one', store.api.post('/queue/previous'));
    },
    [run, store],
  );

  const setMode = useCallback(
    (mode: QueueMode) => {
      const what = 'shuffle' in mode ? 'change shuffle' : 'change repeat';
      void run(what, store.api.post('/queue/mode', { body: mode }));
    },
    [run, store],
  );

  const seek = useCallback(
    (position: number) =>
      run('go to that place', store.api.post('/transport/seek', { body: { position } })),
    [run, store],
  );

  const dismiss = useCallback(() => {
    setProblem(null);
  }, []);

  const canPlay = live && (now !== null || queued);
  const canStop = live && now !== null && transport?.transport_state !== 'Stopped';
  // With nothing current, next plays the first item; previous at the first plays it again. Next at
  // the last starts over if the queue repeats.
  const canSkip = {
    previous: live && queued && queue?.current_index != null,
    next:
      live &&
      ((queue?.items.length ?? 0) > (queue?.current_index ?? -1) + 1 ||
        (queued && queue?.repeat === 'all')),
  };
  return {
    now,
    playing,
    canPlay,
    toggle,
    canStop,
    stop,
    canSkip,
    skip,
    setMode,
    seek,
    volume,
    problem,
    dismiss,
  };
}
