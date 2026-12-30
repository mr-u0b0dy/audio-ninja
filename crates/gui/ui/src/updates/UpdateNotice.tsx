import { useState } from 'react';

import { useDaemonState } from '../api';
import { href } from '../shell/router';
import { browserStorage } from '../storage';
import { loadDismissed, saveDismissed } from './dismissed';
import '../components/components.css';

/** On every view once a newer version is out, until it is put away. */
export function UpdateNotice() {
  const latest = useDaemonState((s) => (s.updates?.available ? s.updates.latest : null));
  const [dismissed, setDismissed] = useState(() => loadDismissed(browserStorage()));
  const version = latest?.version;
  if (!version || version === dismissed) return null;
  return (
    <div className="notice">
      <p role="status">Audio Ninja {version} is out.</p>
      <a className="button" href={href('settings', 'updates')}>
        How to update
      </a>
      <button
        type="button"
        className="button"
        onClick={() => {
          saveDismissed(browserStorage(), version);
          setDismissed(version);
        }}
      >
        Not now
      </button>
    </div>
  );
}
