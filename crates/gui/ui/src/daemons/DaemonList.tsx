import { homeDaemon, useDaemonState } from '../api';
import { StatusDot } from './StatusDot';
import { daemonName, hostOf, isThisComputer } from './known';
import { connectionWords } from './status';
import type { Daemons } from './useDaemons';
import './daemons.css';

/** The daemons this device knows, with the one in use marked. */
export function DaemonList({ daemons, onUse }: { daemons: Daemons; onUse?: () => void }) {
  const status = connectionWords(useDaemonState((s) => s.connection));
  const { known, current, use, forget } = daemons;
  return (
    <ul className="daemon-list" aria-label="Your daemons">
      {known.map((daemon) => {
        const { address } = daemon;
        const name = daemonName(address);
        const inUse = address === current.address;
        // Always in the list, so there is nothing to forget.
        const stays = isThisComputer(address) || address === homeDaemon()?.address;
        return (
          <li key={address} className="daemon-list__row">
            {inUse ? <StatusDot tone={status.tone} /> : null}
            <span className="daemon-list__name">
              <span className="daemon-list__title">{name}</span>
              <span className="daemon-list__detail">
                {inUse ? status.words : isThisComputer(address) ? hostOf(address) : 'Not in use'}
              </span>
            </span>
            {inUse ? null : (
              <button
                type="button"
                className="button"
                aria-label={`Use ${name}`}
                onClick={() => {
                  use(daemon);
                  onUse?.();
                }}
              >
                Use
              </button>
            )}
            {inUse || stays ? null : (
              <button
                type="button"
                className="button"
                aria-label={`Forget ${name}`}
                onClick={() => {
                  forget(address);
                }}
              >
                Forget
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
