import { DaemonList } from '../../daemons/DaemonList';
import type { Daemons } from '../../daemons/useDaemons';
import { href } from '../../shell/router';
import { Section } from './parts';

/** The daemon picker. */
export function DaemonsSection({ daemons }: { daemons: Daemons }) {
  return (
    <Section name="daemons" title="Daemons">
      <p>The computers running Audio Ninja that this device can control.</p>
      <DaemonList daemons={daemons} />
      <a className="button" href={href('connect')}>
        Add a daemon
      </a>
    </Section>
  );
}
