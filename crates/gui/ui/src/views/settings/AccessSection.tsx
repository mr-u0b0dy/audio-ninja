import { useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { isThisComputer } from '../../daemons/known';
import { writePairingCode } from '../../daemons/pairingCode';
import type { Daemons } from '../../daemons/useDaemons';
import { ConfirmButton } from '../room/ConfirmButton';
import { useAction } from '../room/useAction';
import { useRead } from '../room/useRead';
import { QrCode } from './QrCode';
import { CopyCode, Section } from './parts';

const readDlna = (api: ApiClient) => api.get('/dlna');
const LOOPBACK = /^(127\.|localhost$|\[?::1\]?$)/;
type Pairing = Schemas['Pairing'];

/** Who else may control this daemon, and the code they need, for the Android app to scan too. */
export function AccessSection({ daemons }: { daemons: Daemons }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const bind = useDaemonState((s) => s.config?.stored?.config?.api?.bind);
  const dlna = useRead(readDlna).data;
  const action = useAction();
  // Asked for only when someone wants to see it.
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [unsaved, setUnsaved] = useState(false);
  const { address, token } = daemons.current;

  // Its start options win over the setup file. Only these tell what it does now.
  const open = pairing
    ? pairing.open
    : !isThisComputer(address) || dlna?.network_reachable || Boolean(bind && !LOOPBACK.test(bind));

  async function readPairing(): Promise<Pairing> {
    // How this device got here comes first: it may be a name, or a way that the daemon can't see.
    const here = isThisComputer(address) ? [] : [address];
    const answer = await store.api.get('/auth/pairing').catch((error: unknown) => {
      // A daemon from before there was a QR code.
      if (error instanceof ApiError && error.status === 404) return null;
      throw error;
    });
    return {
      open: here.length > 0 || (answer?.open ?? true),
      addresses: [...new Set([...here, ...(answer?.addresses ?? [])])],
      token: answer?.token ?? token,
    };
  }

  const show = () =>
    void action.run('get the code', async () => {
      setPairing(await readPairing());
    });

  const renew = () =>
    void action.run('make a new code', async () => {
      // First, because the old code doesn't open anything afterwards.
      const before = pairing ?? (await readPairing());
      const answer = await store.api.post('/auth/token/rotate');
      setUnsaved(!answer.saved);
      setPairing({ ...before, token: answer.token });
      // This device goes on with it; a daemon that asks for no code needs none.
      if (token) daemons.use({ address, token: answer.token });
    });

  return (
    <Section name="access" title="Phones and other computers" action={action}>
      {!live ? (
        <p>Connect to the daemon to see who can control it.</p>
      ) : open ? (
        <p>Phones and computers on this network can control Audio Ninja, if they have the code.</p>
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
          {pairing ? (
            <Code pairing={pairing} unsaved={unsaved} />
          ) : (
            <button type="button" className="button" disabled={action.busy} onClick={show}>
              Show the code
            </button>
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

function Code({ pairing: { addresses, token }, unsaved }: { pairing: Pairing; unsaved: boolean }) {
  if (!token) {
    return (
      <p>
        To see the code, run <code>audio-ninja token show</code> on that computer.
      </p>
    );
  }
  return (
    <>
      {addresses.length > 0 ? (
        <>
          <p>In the Android app, press Scan the code and hold the phone in front of this:</p>
          <QrCode
            text={writePairingCode({ addresses, token })}
            label="QR code for the Android app"
          />
          <p>
            On other devices, open{' '}
            {addresses.map((address, index) => (
              <span key={address}>
                {index > 0 ? ' or ' : null}
                <span className="settings__path">{address}</span>
              </span>
            ))}{' '}
            in a browser and type the code:
          </p>
        </>
      ) : null}
      <CopyCode key={token} text={token} />
      {unsaved ? <p>This code ends when the daemon stops, because it saves nothing.</p> : null}
      <p>Show it only to people who may control your speakers.</p>
    </>
  );
}
