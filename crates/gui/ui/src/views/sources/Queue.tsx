import { useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import { describeNowPlaying } from '../../player/nowPlaying';
import { RepeatButton, ShuffleButton } from '../../player/QueueModes';
import type { QueueMode } from '../../player/QueueModes';
import { Items } from './Items';
import { SaveQueue } from './SaveQueue';
import { describeItem, splitQueue } from './queueRows';
import type { QueueItem } from './queueRows';
import type { Action } from '../room/useAction';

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
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState('');
  const state = transport?.transport_state ?? 'Stopped';
  const filled = queue !== undefined && queue.items.length > 0;

  const setMode = (mode: QueueMode) => {
    const what = 'shuffle' in mode ? 'change shuffle' : 'change repeat';
    void act.run(what, () => store.api.post('/queue/mode', { body: mode }));
  };
  const handlers = (offset: number) => ({
    onMove: (item: QueueItem, to: number) =>
      act.run(`move ${describeItem(item).title}`, () =>
        store.api.post('/queue/move', { body: { id: item.id, to: offset + to } }),
      ),
    onPlay: (item: QueueItem) => {
      void act.run(`play ${describeItem(item).title}`, () =>
        store.api.post('/queue/play', { body: { id: item.id } }),
      );
    },
    onRemove: (item: QueueItem) => {
      void act.run(`remove ${describeItem(item).title}`, () =>
        store.api.delete('/queue/{id}', { path: { id: item.id } }),
      );
    },
  });
  const after =
    queue?.repeat === 'one'
      ? 'What plays repeats until you press Next.'
      : queue?.repeat === 'all'
        ? `Then the queue starts over${queue.shuffle ? ', mixed again' : ''}.`
        : '';

  return (
    <section className="sources__section sources__queue" aria-labelledby="sources-queue">
      <div className="sources__heading">
        <h2 id="sources-queue" tabIndex={-1}>
          Queue
        </h2>
        <div className="sources__tools">
          <ShuffleButton queue={queue} disabled={!live} onChange={setMode} />
          <RepeatButton queue={queue} disabled={!live} onChange={setMode} />
          {filled ? (
            <>
              <button
                type="button"
                className="link-button"
                aria-label="Save the queue as a playlist"
                aria-expanded={saving}
                disabled={!live}
                onClick={() => {
                  setSaving(!saving);
                  setSaved('');
                }}
              >
                Save
              </button>
              <button
                type="button"
                className="link-button"
                aria-label="Clear the queue"
                disabled={!live}
                onClick={() => void act.run('clear the queue', () => store.api.delete('/queue'))}
              >
                Clear
              </button>
            </>
          ) : null}
        </div>
      </div>
      {saving && filled ? (
        <SaveQueue
          act={act}
          onSaved={(name) => {
            setSaving(false);
            setSaved(name);
          }}
        />
      ) : null}
      {saving || saved ? (
        <p className={saved ? 'sources__hint' : 'visually-hidden'} role="status">
          {saved ? `Saved as “${saved}”.` : ''}
        </p>
      ) : null}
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
            <Items items={played} source={queue} label="Before" {...handlers(0)} />
          ) : null}
        </>
      ) : null}
      {next.length > 0 && queue ? (
        <>
          <Items
            items={next}
            source={queue}
            label="Up next"
            {...handlers(queue.items.length - next.length)}
          />
          {after ? <p className="sources__hint">{after}</p> : null}
          <p className="sources__hint">Drag to reorder. {hint}</p>
        </>
      ) : (
        <p className="sources__hint">
          {filled && after ? after : now ? 'Nothing after this.' : 'The queue is empty.'} {hint}
        </p>
      )}
    </section>
  );
}
