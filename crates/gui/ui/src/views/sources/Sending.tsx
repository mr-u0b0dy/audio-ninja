import { IconButton, Row } from './Row';
import type { UploadItem, Uploader } from './uploads';

/** Files on their way to the daemon, and the ones that didn't make it. */
export function Sending({ items, uploader }: { items: readonly UploadItem[]; uploader: Uploader }) {
  if (items.length === 0) return null;
  return (
    <section className="sources__section sources__sending" aria-labelledby="sources-sending">
      <h2 id="sources-sending">Sending files</h2>
      <ul className="source-list">
        {items.map((item) => {
          const { id, name, state } = item;
          const problem = item.problem && sentence(item.problem);
          return (
            <li key={id} className="source-row">
              <Row
                title={name}
                detail={progressOf(item)}
                tone={state === 'failed' ? 'problem' : 'quiet'}
              />
              {/* Said once. Every percent would be too much. */}
              <span className="visually-hidden" role="alert">
                {problem ? `${name} wasn't sent. ${problem}` : ''}
              </span>
              <IconButton
                icon="close"
                label={state === 'failed' ? `Dismiss ${name}` : `Stop sending ${name}`}
                onPress={() => {
                  uploader.dismiss(id);
                }}
              />
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function progressOf({ state, sent, problem }: UploadItem): string {
  if (state === 'failed') return `Not sent. ${sentence(problem ?? '')}`;
  if (state === 'waiting') return 'Waiting';
  return sent < 1 ? `${Math.floor(sent * 100)} % sent` : 'Sent. Checking the file';
}

/** The daemon's own messages start in lower case. */
const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
