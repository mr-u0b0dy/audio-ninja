import { DaemonList } from '../../daemons/DaemonList';
import { useDaemons } from '../../daemons/useDaemons';
import { href } from '../../shell/router';

/** The daemon picker. */
export function DaemonsSection() {
  const daemons = useDaemons();
  return (
    <section className="settings__section" aria-labelledby="settings-daemons">
      <h2 id="settings-daemons" tabIndex={-1}>
        Daemons
      </h2>
      <p>The computers running Audio Ninja that this device can control.</p>
      <DaemonList daemons={daemons} />
      <a className="button" href={href('connect')}>
        Add a daemon
      </a>
    </section>
  );
}
