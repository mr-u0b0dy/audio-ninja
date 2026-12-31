import { useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import { daemonName } from '../../daemons/known';
import { phoneApp } from '../../phone';
import { Section } from './parts';

/** The list of licences comes with the packages (A6); only on a phone nobody could open it there. */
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
      {phoneApp() ? <Licences /> : null}
    </Section>
  );
}

/** Long, so it is read only when someone asks for it. */
function Licences() {
  const [text, setText] = useState<string | null>(null);
  if (text === null) {
    return (
      <button
        type="button"
        className="button"
        onClick={() => {
          setText(phoneApp()?.licences() ?? '');
        }}
      >
        Licences of other software in this app
      </button>
    );
  }
  return (
    <pre className="settings__licences" tabIndex={0} aria-label="Licences">
      {text || 'This build has no list of licences.'}
    </pre>
  );
}
