import { useDaemonState } from '../api';
import { href } from '../shell/router';
import { nameOfFile } from './nowPlaying';
import './player.css';

const SHOWN = 3;

/** The next few items of the queue. Nothing when there are none. */
export function UpNext() {
  const queue = useDaemonState((s) => s.queue);
  const next = queue?.items.slice((queue.current_index ?? -1) + 1) ?? [];
  if (next.length === 0) return null;
  return (
    <section className="up-next" aria-labelledby="up-next">
      <h2 id="up-next">Up next</h2>
      <ol>
        {next.slice(0, SHOWN).map((item) => {
          const file = item.file ?? item.library;
          const { title, detail } = file
            ? nameOfFile(file)
            : { title: item.url ?? '', detail: 'Internet radio' };
          return (
            <li key={item.id}>
              <span className="up-next__title">{item.title ?? title}</span>
              <span className="up-next__detail">{detail}</span>
            </li>
          );
        })}
      </ol>
      <a href={href('sources', 'queue')}>
        {next.length > SHOWN ? `Open queue, ${next.length} waiting` : 'Open queue'}
      </a>
    </section>
  );
}
