/** What can be done with a track, folder, album or artist, each named by its library path. */
import { useDaemonState, useDaemonStore } from '../../api';
import type { Action } from '../room/useAction';
import { addToPlaylist, addToQueue, playNow } from './play';
import type { PlaylistSummary } from './playlistNames';

export interface LibraryActions {
  /** Whether the daemon answers. */
  live: boolean;
  play: (path: string, title: string) => void;
  add: (path: string, title: string) => Promise<boolean>;
  /** Where `add` puts it, in words. */
  to: string;
}

/** `target` is the playlist that is added to; undefined is the queue. */
export function useLibraryActions(
  act: Action,
  target: PlaylistSummary | undefined,
): LibraryActions {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  return {
    live,
    play: (path, title) => {
      void act.run(`play ${title}`, () => playNow(store, { library: path }));
    },
    add: (path, title) =>
      act.run(`add ${title}`, () =>
        target ? addToPlaylist(store, target.id, path) : addToQueue(store, { library: path }),
      ),
    to: target?.name ?? 'the queue',
  };
}
