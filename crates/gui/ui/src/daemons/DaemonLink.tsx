import { useDaemonState, useDaemonStore } from '../api';
import { href } from '../shell/router';
import { StatusDot } from './StatusDot';
import { daemonName } from './known';
import { connectionWords } from './status';
import './daemons.css';

/** Which daemon this is and whether it is connected; opens the picker. */
export function DaemonLink({ compact = false }: { compact?: boolean }) {
  const store = useDaemonStore();
  const connection = useDaemonState((s) => s.connection);
  const { tone, words } = connectionWords(connection);
  return (
    <a
      className={compact ? 'daemon-link daemon-link--compact' : 'daemon-link'}
      href={href('settings', 'daemons')}
    >
      <StatusDot tone={tone} />
      <span className="daemon-link__label">
        {daemonName(store.daemon.address)}
        <span className={tone === 'ok' ? 'visually-hidden' : undefined}>
          , {words.toLowerCase()}
        </span>
        <span className="visually-hidden">. Choose a daemon</span>
      </span>
    </a>
  );
}
