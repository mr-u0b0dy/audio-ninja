import './App.css';
import { useDaemonState, useDaemonStore } from './api';
import type { ConnectionStatus } from './api';

/** The colour key: a mark in each state colour, labelled in --ink (usage.ts). */
const KEY = [
  { id: 'live', label: 'Live sound' },
  { id: 'height', label: 'Height' },
  { id: 'lfe', label: 'Subwoofer (LFE)' },
  { id: 'zone', label: 'Stereo zone' },
] as const;

function describeConnection(connection: ConnectionStatus, address: string): string {
  const host = address.replace(/^https?:\/\//, '');
  switch (connection.phase) {
    case 'live':
      return `Connected to the daemon at ${host} (version ${connection.version}).`;
    case 'retrying':
      return `${connection.error.message}. Trying again.`;
    case 'unauthorized':
      return `The daemon at ${host} needs its code.`;
    default:
      return `Connecting to the daemon at ${host}.`;
  }
}

/** One line about the daemon until J3 has the status dot, picker and pairing screen. */
function DaemonLine() {
  const store = useDaemonStore();
  const connection = useDaemonState((s) => s.connection);
  const playing = useDaemonState((s) => s.transport?.transport_state);
  return (
    <p className="scaffold__note" role="status">
      {describeConnection(connection, store.daemon.address)}
      {connection.phase === 'live' && playing ? ` ${playing}.` : null}
    </p>
  );
}

/**
 * Placeholder for the app shell (J3). It shows that the tokens, font, theme and
 * the connection to the daemon work in every client; it has no controls.
 */
export function App() {
  return (
    <main className="scaffold">
      <h1 className="scaffold__name">Audio Ninja</h1>
      <p className="scaffold__note">The new app starts here. Its screens are on the way.</p>
      <DaemonLine />
      <ul className="scaffold__key" aria-label="Colour key">
        {KEY.map(({ id, label }) => (
          <li key={id} className="scaffold__key-item">
            <span className={`scaffold__mark scaffold__mark--${id}`} aria-hidden="true" />
            {label}
          </li>
        ))}
      </ul>
    </main>
  );
}
