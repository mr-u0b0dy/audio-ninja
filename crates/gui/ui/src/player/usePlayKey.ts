import { useEffect } from 'react';

import type { Player } from './usePlayer';

/** What does something of its own with the Space key, or could. */
const CONTROLS =
  'a, button, input, select, textarea, summary, [contenteditable], [role], [tabindex="0"]';

/** Space plays and pauses while no control has the keyboard. */
export function usePlayKey({ canPlay, toggle }: Pick<Player, 'canPlay' | 'toggle'>) {
  useEffect(() => {
    if (!canPlay) return;
    const press = (event: KeyboardEvent) => {
      if (event.key !== ' ' || event.ctrlKey || event.metaKey || event.altKey) return;
      if (event.defaultPrevented || (event.target as Element).closest(CONTROLS)) return;
      // Or the page scrolls.
      event.preventDefault();
      if (!event.repeat) toggle();
    };
    document.addEventListener('keydown', press);
    return () => {
      document.removeEventListener('keydown', press);
    };
  }, [canPlay, toggle]);
}
