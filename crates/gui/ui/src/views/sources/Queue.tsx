import { useLayoutEffect, useRef, useState } from 'react';
import type { CSSProperties, KeyboardEvent, PointerEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import { Icon } from '../../components/Icon';
import { describeNowPlaying } from '../../player/nowPlaying';
import { IconButton, Row } from './Row';
import { describeItem, dropIndex, moved, splitQueue } from './queueRows';
import type { QueueItem } from './queueRows';
import type { Action } from '../room/useAction';

const STEP = 100;

/** What plays, then what comes next. `hint` ends the section. */
export function Queue({ act, hint }: { act: Action; hint: string }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const queue = useDaemonState((s) => s.queue);
  const transport = useDaemonState((s) => s.transport);
  const receivers = useDaemonState((s) => s.receivers);
  const playing = useDaemonState((s) => s.now_playing);
  const now = describeNowPlaying(transport, queue, receivers, playing);
  const { played, next } = splitQueue(queue, transport, receivers);
  const [showPlayed, setShowPlayed] = useState(false);
  const state = transport?.transport_state ?? 'Stopped';

  return (
    <section className="sources__section sources__queue" aria-labelledby="sources-queue">
      <div className="sources__heading">
        <h2 id="sources-queue" tabIndex={-1}>
          Queue
        </h2>
        {queue && queue.items.length > 0 ? (
          <button
            type="button"
            className="link-button"
            aria-label="Clear the queue"
            disabled={!live}
            onClick={() => void act.run('clear the queue', () => store.api.delete('/queue'))}
          >
            Clear
          </button>
        ) : null}
      </div>
      {now ? (
        <div className="queue-now">
          <p>{state}</p>
          <p className="queue-now__title">{now.title}</p>
          <p>{now.artist ? `${now.artist} · ${now.detail}` : now.detail}</p>
        </div>
      ) : null}
      {played.length > 0 ? (
        <>
          <button
            type="button"
            className="link-button"
            aria-expanded={showPlayed}
            onClick={() => {
              setShowPlayed(!showPlayed);
            }}
          >
            {showPlayed ? 'Hide what came before' : `Show what came before, ${played.length}`}
          </button>
          {showPlayed && queue ? (
            <Items items={played} offset={0} queue={queue} act={act} label="Before" />
          ) : null}
        </>
      ) : null}
      {next.length > 0 && queue ? (
        <>
          <Items
            items={next}
            offset={queue.items.length - next.length}
            queue={queue}
            act={act}
            label="Up next"
          />
          <p className="sources__hint">Drag to reorder. {hint}</p>
        </>
      ) : (
        <p className="sources__hint">
          {now ? 'Nothing after this.' : 'The queue is empty.'} {hint}
        </p>
      )}
    </section>
  );
}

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

/** Part of the queue, from `offset` on. Rows move by dragging, or with the arrow keys. */
function Items({
  items,
  offset,
  queue,
  act,
  label,
}: {
  items: readonly QueueItem[];
  offset: number;
  queue: Schemas['QueueView'];
  act: Action;
  label: string;
}) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const [shown, setShown] = useState(STEP);
  const [drag, setDrag] = useState<Drag | null>(null);
  /** Shown where it was put until the daemon's next queue, which has it there. */
  const [placed, setPlaced] = useState<{ id: string; to: number; on: typeof queue } | null>(null);
  const [said, setSaid] = useState('');
  const list = useRef<HTMLUListElement>(null);
  const keepFocus = useRef<string | null>(null);

  const order = placed?.on === queue ? moved(items, placed.id, placed.to) : items;

  // Moving a row in the page takes the keyboard's place from its handle.
  useLayoutEffect(() => {
    if (keepFocus.current === null) return;
    list.current
      ?.querySelector<HTMLElement>(`[data-handle="${CSS.escape(keepFocus.current)}"]`)
      ?.focus();
    keepFocus.current = null;
  }, [order]);

  async function move(item: QueueItem, to: number) {
    setPlaced({ id: item.id, to, on: queue });
    const { title } = describeItem(item);
    const done = await act.run(`move ${title}`, () =>
      store.api.post('/queue/move', { body: { id: item.id, to: offset + to } }),
    );
    if (done) setSaid(`${title}, ${to + 1} of ${items.length}`);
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
                    void act.run(`play ${title}`, () =>
                      store.api.post('/queue/play', { body: { id: item.id } }),
                    );
                  },
                }}
              />
              <IconButton
                icon="close"
                label={`Remove ${title}`}
                disabled={!live}
                onPress={() => {
                  void act.run(`remove ${title}`, () =>
                    store.api.delete('/queue/{id}', { path: { id: item.id } }),
                  );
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
