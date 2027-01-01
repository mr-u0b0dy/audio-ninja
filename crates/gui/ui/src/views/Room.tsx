import { useEffect, useRef } from 'react';

import { useRoute } from '../shell/router';
import { LayoutEditor } from './room/LayoutEditor';
import { SparePhone } from '../spare-phone/SparePhone';
import { RoomOverview } from './room/RoomOverview';

/**
 * The room as it is, the layout editor at `#/room/edit`, and what makes a spare phone a speaker at
 * `#/room/spare-phone`.
 */
export function Room() {
  const screen = useRoute().rest[0];
  const editing = screen === 'edit';
  const content = useRef<HTMLDivElement>(null);
  const shown = useRef(screen);

  useEffect(() => {
    // The link that led here went with the other screen, and the keyboard's place with it.
    if (shown.current !== screen && document.activeElement === document.body) {
      content.current?.focus();
    }
    shown.current = screen;
  }, [screen]);

  return (
    <div ref={content} className={editing ? 'room room--editing' : 'room'} tabIndex={-1}>
      {editing ? <LayoutEditor /> : screen === 'spare-phone' ? <SparePhone /> : <RoomOverview />}
    </div>
  );
}
