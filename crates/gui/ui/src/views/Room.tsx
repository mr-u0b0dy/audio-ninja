import { useEffect, useRef } from 'react';

import { useRoute } from '../shell/router';
import { LayoutEditor } from './room/LayoutEditor';
import { RoomOverview } from './room/RoomOverview';

/** The room as it is, and the layout editor at `#/room/edit`. */
export function Room() {
  const editing = useRoute().rest[0] === 'edit';
  const content = useRef<HTMLDivElement>(null);
  const shown = useRef(editing);

  useEffect(() => {
    // The link that led here went with the other screen, and the keyboard's place with it.
    if (shown.current !== editing && document.activeElement === document.body) {
      content.current?.focus();
    }
    shown.current = editing;
  }, [editing]);

  return (
    <div ref={content} className={editing ? 'room room--editing' : 'room'} tabIndex={-1}>
      {editing ? <LayoutEditor /> : <RoomOverview />}
    </div>
  );
}
