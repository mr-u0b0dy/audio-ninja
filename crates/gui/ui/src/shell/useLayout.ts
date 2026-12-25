import { useSyncExternalStore } from 'react';

/** Widths from ui-spec.md, Navigation. CSS that must match uses the same numbers. */
export type Layout = 'phone' | 'tablet' | 'desktop';
export const TABLET_MIN = 600;
export const DESKTOP_MIN = 1024;

const atLeast = (width: number) => `(min-width: ${width}px)`;

function subscribe(listener: () => void): () => void {
  const queries = [TABLET_MIN, DESKTOP_MIN].map((w) => window.matchMedia(atLeast(w)));
  for (const query of queries) query.addEventListener('change', listener);
  return () => {
    for (const query of queries) query.removeEventListener('change', listener);
  };
}

function read(): Layout {
  if (window.matchMedia(atLeast(DESKTOP_MIN)).matches) return 'desktop';
  return window.matchMedia(atLeast(TABLET_MIN)).matches ? 'tablet' : 'phone';
}

/**
 * For what differs in structure (rail or tabs, a table or a list). Leave spacing and columns to
 * CSS media queries.
 */
export function useLayout(): Layout {
  return useSyncExternalStore(subscribe, read);
}
