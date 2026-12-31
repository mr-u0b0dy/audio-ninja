import { useDaemonState, useDaemonStore } from '../api';
import { ErrorBanner } from '../components/ErrorBanner';
import { isThisComputer } from '../daemons/known';
import { phoneTrouble } from '../daemons/pair';
import { href } from './router';

/** On every view while the daemon is away. What the views show is then its last known state. */
export function ConnectionBanner() {
  const store = useDaemonStore();
  const connection = useDaemonState((s) => s.connection);
  if (connection.phase !== 'retrying') return null;
  return (
    <ErrorBanner
      actions={
        <>
          <button
            type="button"
            className="button"
            onClick={() => {
              store.retryNow();
            }}
          >
            Try now
          </button>
          <a className="button" href={href('settings', 'daemons')}>
            Choose a daemon
          </a>
        </>
      }
    >
      {phoneTrouble() ?? `${connection.error.message}.`} Trying again.
      {isThisComputer(store.daemon.address) ? ' Is audio-ninja-daemon running?' : null}
    </ErrorBanner>
  );
}
