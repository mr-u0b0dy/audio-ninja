import { useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { isThisComputer } from '../../daemons/known';
import type { Daemons } from '../../daemons/useDaemons';
import { ConfirmButton } from '../room/ConfirmButton';
import { useAction } from '../room/useAction';
import { useRead } from '../room/useRead';
import { CopyCode, Section } from './parts';

const readDlna = (api: ApiClient) => api.get('/dlna');
const LOOPBACK = /^(127\.|localhost$|\[?::1\]?$)/;

/** Who else may control this daemon, and the code they need. K2 adds the QR code. */
export function AccessSection({ daemons }: { daemons: Daemons }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const bind = useDaemonState((s) => s.config?.stored?.config?.api?.bind);
  const dlna = useRead(readDlna).data;
  const action = useAction();
  const [shown, setShown] = useState(false);
  const [unsaved, setUnsaved] = useState(false);
  const { address, token } = daemons.current;
  const [made, setMade] = useState<string | null>(null);
  // A daemon on this computer asks for no code, so this device may never have needed it.
  const code = made ?? token;

  // Its start options win over the setup file. Only these three tell what it does now.
  const open =
    !isThisComputer(address) || dlna?.network_reachable || Boolean(bind && !LOOPBACK.test(bind));

  const renew = () =>
    void action.run('make a new code', async () => {
      const answer = await store.api.post('/auth/token/rotate');
      setMade(answer.token);
      setUnsaved(!answer.saved);
      setShown(true);
      // This device goes on with it; a daemon that asks for no code needs none.
      if (token) daemons.use({ address, token: answer.token });
    });

  return (
    <Section name="access" title="Phones and other computers" action={action}>
      {!live ? (
        <p>Connect to the daemon to see who can control it.</p>
      ) : open ? (
        <p>
          Phones and computers on this network can control Audio Ninja, if they have the code. On
          the other device, open{' '}
          {isThisComputer(address) ? (
            <>
              this computer’s address with <code>:{new URL(address).port || '80'}</code> after it
            </>
          ) : (
            <span className="settings__path">{address}</span>
          )}{' '}
          in a browser. In the desktop or Android app, open Settings, then Add a daemon.
        </p>
      ) : (
        <>
          <p>Only the computer it runs on can control Audio Ninja.</p>
          <p>
            To let other devices in, start the daemon with{' '}
            <code className="settings__option">--bind 0.0.0.0</code>, or set <code>bind</code> under{' '}
            <code>[api]</code> in its setup file. Do that only on a network you trust.
          </p>
        </>
      )}
      {live && open ? (
        <>
          {code && shown ? (
            <>
              <CopyCode key={code} text={code} />
              {unsaved ? (
                <p>This code ends when the daemon stops, because it saves nothing.</p>
              ) : null}
            </>
          ) : code ? (
            <button
              type="button"
              className="button"
              onClick={() => {
                setShown(true);
              }}
            >
              Show the code
            </button>
          ) : (
            <p>
              To see the code, run <code>audio-ninja token show</code> on that computer.
            </p>
          )}
          <ConfirmButton
            question="Every other phone, computer and browser that uses the code is signed out, and needs the new one."
            confirm="Make a new code"
            disabled={!live || action.busy}
            onConfirm={renew}
          >
            New code
          </ConfirmButton>
        </>
      ) : null}
    </Section>
  );
}
