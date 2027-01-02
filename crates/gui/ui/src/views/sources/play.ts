/** Adding to the queue and playing now: the same few calls from every section. */
import type { DaemonStore, Schemas } from '../../api';

export type Playable = { library: string } | { file: string } | { url: string; title?: string };

/** After what plays, so that the rest of the queue follows. */
const nextPlace = (store: DaemonStore): number => (store.getState().queue?.current_index ?? -1) + 1;

export async function addToQueue(store: DaemonStore, what: Playable): Promise<void> {
  if ('library' in what) {
    await store.api.post('/library/queue', { body: { path: what.library, play: false } });
  } else {
    await store.api.post('/queue', { body: what });
  }
}

/** At the end of the playlist `id`. */
export async function addToPlaylist(
  store: DaemonStore,
  id: string,
  library: string,
): Promise<void> {
  await store.api.post('/playlists/{id}/items', { path: { id }, body: { library } });
}

export async function playNow(store: DaemonStore, what: Playable): Promise<void> {
  const position = nextPlace(store);
  if ('library' in what) {
    await store.api.post('/library/queue', { body: { path: what.library, position, play: true } });
    return;
  }
  const { item } = (await store.api.post('/queue', { body: { ...what, position } })) as {
    item: Schemas['QueueItem'];
  };
  try {
    await store.api.post('/queue/play', { body: { id: item.id } });
  } catch (error) {
    // Left in the queue, it would stop the music again later.
    await store.api.delete('/queue/{id}', { path: { id: item.id } }).catch(() => undefined);
    throw error;
  }
}
