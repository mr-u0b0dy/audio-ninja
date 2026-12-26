/** The queue as the Sources view shows it. Kept apart from React so that it is easy to test. */
import type { Schemas } from '../../api';
import { isTheFile, nameOfFile } from '../../player/nowPlaying';

export type QueueItem = Schemas['QueueItem'];

export interface QueueParts {
  /** Before the current item. */
  played: QueueItem[];
  /** Still to come, in order. */
  next: QueueItem[];
}

/**
 * What is loaded has its own place above the list, so it isn't in either part. When the current
 * item isn't what is loaded (after a restart, or while a phone plays), it is the next one.
 */
export function splitQueue(
  queue: Schemas['QueueView'] | undefined,
  transport: Schemas['PlaybackStatus'] | undefined,
  receivers: Schemas['ReceiversView'] | undefined,
): QueueParts {
  if (!queue) return { played: [], next: [] };
  const { items, current_index: at } = queue;
  const current = at === null ? undefined : items[at];
  if (at === null || !current) return { played: [], next: items };
  const loaded =
    !receivers?.active &&
    ((Boolean(transport?.file) && isTheFile(current, transport?.file ?? '')) ||
      (current.url !== undefined && transport?.stream?.url === current.url));
  return { played: items.slice(0, at), next: items.slice(loaded ? at + 1 : at) };
}

/** An item's name and what it is. */
export function describeItem(item: QueueItem): { title: string; detail: string } {
  const file = item.file ?? item.library;
  const { title, detail } = file
    ? nameOfFile(file)
    : { title: item.url ?? '', detail: 'Internet radio · plays until stopped' };
  return { title: item.title ?? title, detail };
}

/** `items` with the one called `id` at `to`. */
export function moved(items: readonly QueueItem[], id: string, to: number): QueueItem[] {
  const item = items.find((i) => i.id === id);
  if (!item) return [...items];
  const rest = items.filter((i) => i !== item);
  return [...rest.slice(0, to), item, ...rest.slice(to)];
}

/** Where row `from` lands when let go at `y`. `middles`: each row's, before the drag began. */
export function dropIndex(middles: readonly number[], from: number, y: number): number {
  return middles.filter((middle, i) => i !== from && middle < y).length;
}
