import type { DaemonConnection } from '../api';
import { phoneApp } from '../phone';
import { hostOf } from './known';
import { phoneTrouble } from './pair';
import { usePhoneNetwork } from './usePhoneNetwork';

/** In the Android app: the daemons on this Wi-Fi, or why the phone can't see any. */
export function FoundDaemons({
  known,
  onPick,
}: {
  known: readonly DaemonConnection[];
  /** With its code, if this phone has it. */
  onPick: (daemon: DaemonConnection) => void;
}) {
  const { network, found } = usePhoneNetwork();

  if (network !== 'ok') {
    return (
      <section className="connect__problem" aria-label="Wi-Fi">
        <p role="status">{phoneTrouble()}</p>
        {network === 'blocked' ? (
          <button
            type="button"
            className="button"
            onClick={() => {
              phoneApp()?.openSettings();
            }}
          >
            Open Android’s settings
          </button>
        ) : null}
      </section>
    );
  }
  return (
    <section aria-label="On this Wi-Fi">
      <h2>On this Wi-Fi</h2>
      <p className="connect__intro" role="status">
        {found.length > 0 ? null : 'Looking for computers that run Audio Ninja…'}
      </p>
      <ul className="daemon-list">
        {found.map(({ name, address }) => {
          const token = known.find((d) => d.address === address)?.token ?? null;
          return (
            <li key={address} className="daemon-list__row">
              <span className="daemon-list__name">
                <span className="daemon-list__title">{name || hostOf(address)}</span>
                <span className="daemon-list__detail">
                  {hostOf(address)}
                  {token ? null : ', needs its code'}
                </span>
              </span>
              <button
                type="button"
                className="button"
                aria-label={`Connect to ${name || hostOf(address)}`}
                onClick={() => {
                  onPick({ address, token });
                }}
              >
                Connect
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
