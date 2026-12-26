import { useDaemonState, useDaemonStore } from '../../api';
import { daemonName } from '../../daemons/known';
import { Section } from './parts';

/** Updates and the list of licences come with the release packages (A6). */
export function AboutSection() {
  const store = useDaemonStore();
  const version = useDaemonState((s) =>
    s.connection.phase === 'live' ? s.connection.version : null,
  );
  const where = daemonName(store.daemon.address);
  return (
    <Section name="about" title="About">
      <p>
        {version === null
          ? `The daemon on ${where} doesn’t answer, so its version isn’t known.`
          : `Audio Ninja ${version} · daemon on ${where === 'This computer' ? 'this computer' : where}`}
      </p>
      <p>
        Free and open source, under the Apache License 2.0. The typeface is Schibsted Grotesk, under
        the SIL Open Font License.
      </p>
    </Section>
  );
}
