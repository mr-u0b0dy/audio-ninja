/**
 * Which screen is open, kept after the `#` of the address: `#/room/edit` is the view `room` with
 * `rest` `['edit']`. That needs nothing from whoever serves the page, so it works the same in the
 * desktop app, the web UI the daemon serves and on Android, and the back button works.
 */
import { useMemo, useSyncExternalStore } from 'react';

export const VIEW_IDS = [
  'now-playing',
  'sources',
  'room',
  'sound',
  'calibrate',
  'health',
  'settings',
  /** Phone only: the views that have no tab. */
  'more',
  /** The pairing screen, without the shell around it. */
  'connect',
  /** The first setup, without the shell too: `src/first-run/`. */
  'first-run',
] as const;
export type ViewId = (typeof VIEW_IDS)[number];

export interface Route {
  view: ViewId;
  /** What follows the view, for a view's own use: `#/room/edit` gives `['edit']`. */
  rest: readonly string[];
}

const isViewId = (text: string | undefined): text is ViewId =>
  (VIEW_IDS as readonly (string | undefined)[]).includes(text);

/** Anything unknown is Now playing, the home view. */
export function parseRoute(hash: string): Route {
  const [view, ...rest] = hash.replace(/^#?\/?/, '').split('/');
  if (!isViewId(view)) return { view: 'now-playing', rest: [] };
  return { view, rest: rest.filter(Boolean).map(decode) };
}

function decode(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}

/** For links: `<a href={href('room', 'edit')}>`. */
export function href(view: ViewId, ...rest: string[]): string {
  return `#/${[view, ...rest.map(encodeURIComponent)].join('/')}`;
}

/** Go to a view from code. `replace` leaves no step for the back button. */
export function navigate(to: string, { replace = false } = {}): void {
  if (replace) window.location.replace(to);
  else window.location.hash = to;
}

function subscribe(listener: () => void): () => void {
  window.addEventListener('hashchange', listener);
  return () => {
    window.removeEventListener('hashchange', listener);
  };
}

export function useRoute(): Route {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash);
  return useMemo(() => parseRoute(hash), [hash]);
}
