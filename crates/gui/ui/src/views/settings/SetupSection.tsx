import { useDaemonState } from '../../api';
import { href } from '../../shell/router';
import { Section } from './parts';

/** Where the setup is kept, and the way back into the first setup. */
export function SetupSection() {
  const config = useDaemonState((s) => s.config);
  if (!config) return null;
  const { stored } = config;
  return (
    <Section name="setup" title="Saved setup">
      {stored?.persistent ? (
        <>
          <p>
            Room, speakers, sound and sources save as you change them, and come back when the daemon
            restarts.
          </p>
          {stored.path ? (
            <p className="settings__hint">
              On the daemon’s computer: <span className="settings__path">{stored.path}</span>
            </p>
          ) : null}
        </>
      ) : (
        <p>
          Nothing is saved: this daemon was started that way, and forgets everything when it stops.
        </p>
      )}
      <a className="button" href={href('first-run', 'speakers')}>
        Set up the speakers again
      </a>
    </Section>
  );
}
