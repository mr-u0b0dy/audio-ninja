import { useLayoutEffect, useRef, useState } from 'react';
import type { CSSProperties, KeyboardEvent, PointerEvent } from 'react';

import { useDaemonState } from '../../api';
import { Icon } from '../../components/Icon';
import { IconButton, Row } from './Row';
import { describeItem, dropIndex, moved } from './queueRows';
import type { QueueItem } from './queueRows';

const STEP = 100;

interface Drag {
  from: number;
  to: number;
  /** How far the row has gone, and its height: the others make room for it. */
  by: number;
  height: number;
  /** Where the pointer took it, and the middle of each row then, from the top of the list. */
  start: number;
  middles: number[];
}

/**
 * How a row is drawn while one is dragged. The rows keep their places in the page until it is let
 * go: a row that is moved there loses the pointer.
 */
function shift({ from, to, by, height }: Drag, at: number): CSSProperties {
  const rows =
    at === from ? by : (Number(at < from && at >= to) - Number(at > from && at <= to)) * height;
  return rows === 0 ? {} : { transform: `translateY(${rows}px)` };
}

/** Part of the queue, or a playlist. Rows move by dragging, or with the arrow keys. */
export function Items({
  items,
  source,
  label,
  onMove,
  onPlay,
  onRemove,
}: {
  items: readonly QueueItem[];
  /** What the daemon sent that `items` come from: another object after every change. */
  source: object;
  label: string;
  /** To this place in `items`. Answers whether it worked. */
  onMove: (item: QueueItem, to: number) => Promise<boolean>;
  onPlay: (item: QueueItem) => void;
  onRemove: (item: QueueItem) => void;
}) {
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [shown, setShown] = useState(STEP);
  const [drag, setDrag] = useState<Drag | null>(null);
  /** Shown where it was put until the daemon's next answer, which has it there. */
  const [placed, setPlaced] = useState<{ id: string; to: number; on: object } | null>(null);
  const [said, setSaid] = useState('');
  const list = useRef<HTMLUListElement>(null);
  const keepFocus = useRef<string | null>(null);

  const order = placed?.on === source ? moved(items, placed.id, placed.to) : items;

  // Moving a row in the page takes the keyboard's place from its handle.
  useLayoutEffect(() => {
    if (keepFocus.current === null) return;
    list.current
      ?.querySelector<HTMLElement>(`[data-handle="${CSS.escape(keepFocus.current)}"]`)
      ?.focus();
    keepFocus.current = null;
  }, [order]);

  async function move(item: QueueItem, to: number) {
    setPlaced({ id: item.id, to, on: source });
    const { title } = describeItem(item);
    if (await onMove(item, to)) setSaid(`${title}, ${to + 1} of ${items.length}`);
    else setPlaced(null);
  }

  function onKeyDown(event: KeyboardEvent, item: QueueItem, at: number) {
    const by = { ArrowUp: -1, ArrowDown: 1 }[event.key];
    if (by === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const to = at + by;
    if (to < 0 || to >= items.length) return;
    keepFocus.current = item.id;
    void move(item, to);
  }

  function begin(event: PointerEvent, from: number) {
    if (event.button !== 0 || !list.current) return;
    // The rest of the drag comes here, also from outside the handle.
    event.currentTarget.setPointerCapture(event.pointerId);
    const top = list.current.getBoundingClientRect().top;
    const boxes = Array.from(list.current.children, (row) => row.getBoundingClientRect());
    setDrag({
      from,
      to: from,
      by: 0,
      height: boxes[from]?.height ?? 0,
      start: event.clientY - top,
      middles: boxes.map((box) => box.top + box.height / 2 - top),
    });
  }

  function follow(event: PointerEvent) {
    if (!drag || !list.current) return;
    // From the list's top, which moves when the page scrolls.
    const y = event.clientY - list.current.getBoundingClientRect().top;
    setDrag({ ...drag, by: y - drag.start, to: dropIndex(drag.middles, drag.from, y) });
  }

  function drop(item: QueueItem) {
    if (!drag) return;
    setDrag(null);
    if (drag.to !== drag.from) void move(item, drag.to);
  }

  return (
    <>
      <ul ref={list} className="source-list" aria-label={label}>
        {order.slice(0, shown).map((item, at) => {
          const { title, detail } = describeItem(item);
          return (
            <li
              key={item.id}
              className={`source-row${drag?.from === at ? ' source-row--dragged' : ''}`}
              style={drag ? shift(drag, at) : undefined}
            >
              <button
                type="button"
                className="queue-handle"
                data-handle={item.id}
                aria-label={`Move ${title}`}
                title="Drag, or use the up and down arrow keys"
                disabled={!live}
                onKeyDown={(event) => {
                  onKeyDown(event, item, at);
                }}
                onPointerDown={(event) => {
                  begin(event, at);
                }}
                onPointerMove={follow}
                onPointerUp={() => {
                  drop(item);
                }}
                onPointerCancel={() => {
                  setDrag(null);
                }}
              >
                <Icon name="grip" size={16} />
              </button>
              <Row
                title={title}
                detail={detail}
                press={{
                  label: `Play ${title}`,
                  disabled: !live,
                  onPress: () => {
                    onPlay(item);
                  },
                }}
              />
              <IconButton
                icon="close"
                label={`Remove ${title}`}
                disabled={!live}
                onPress={() => {
                  onRemove(item);
                }}
              />
            </li>
          );
        })}
      </ul>
      <span className="visually-hidden" role="status">
        {said}
      </span>
      {items.length > shown ? (
        <button
          type="button"
          className="button"
          onClick={() => {
            setShown(shown + STEP);
          }}
        >
          Show more, {items.length - shown} left
        </button>
      ) : null}
    </>
  );
}
