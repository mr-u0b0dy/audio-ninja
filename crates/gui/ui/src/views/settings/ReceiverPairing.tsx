import { useState } from 'react';

import { useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import type { Action } from '../room/useAction';
import { CopyCode, PairingCode, Switch } from './parts';

/** Pairs a receiver with the servers that play to it, so that others can be kept out. */
export function ReceiverPairing({
  receiver: { id, label },
  pairing,
  action,
  enabled,
}: {
  receiver: Schemas['Receiver'];
  pairing: Schemas['ReceiverPairing'];
  action: Action;
  enabled: boolean;
}) {
  const store = useDaemonStore();
  const [token, setToken] = useState<string>();
  const { open, code, waiting, just_paired: paired, servers } = pairing;
  const change = (what: string, body: { open?: boolean; unpaired_access?: boolean }) =>
    void action.run(what, () => store.api.post('/receivers/{id}/pairing', { path: { id }, body }));

  return (
    <div className="settings__pairing" role="group" aria-label={`Pairing with ${label}`}>
      <div role="status" className="settings__steps">
        {open && code ? (
          <>
            <p>
              {pairing.wrong_codes > 0
                ? 'That code was wrong. Type this one into the server:'
                : 'Type this code into the server:'}
            </p>
            <PairingCode code={code} />
          </>
        ) : open ? (
          <p>Now add or pair Audio Ninja in the server. If it wants a code, the code shows here.</p>
        ) : waiting ? (
          <p>“{waiting}” wants to pair. Press Pair a server, then try again there.</p>
        ) : paired ? (
          <p>Paired with “{paired}”.</p>
        ) : null}
      </div>
      <button
        type="button"
        className="button"
        disabled={!enabled}
        onClick={() => {
          change(open ? 'stop pairing' : 'start pairing', { open: !open });
        }}
      >
        {open ? 'Stop pairing' : 'Pair a server'}
      </button>
      {servers.length > 0 ? (
        <ul className="settings__list" aria-label="Paired servers">
          {servers.map((server) => (
            <li key={server.id}>
              <span className="settings-switch__text">
                <span className="settings__name">{server.name}</span>
                <span className="settings__hint">
                  {server.connected ? 'Paired, connected' : 'Paired, not connected'}
                </span>
              </span>
              <button
                type="button"
                className="button"
                disabled={!enabled}
                aria-label={`Forget ${server.name}`}
                onClick={() =>
                  void action.run(`forget ${server.name}`, () =>
                    store.api.delete('/receivers/{id}/pairing/{server}', {
                      path: { id, server: server.id },
                    }),
                  )
                }
              >
                Forget
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      <Switch
        label="Only paired servers can play"
        detail="Any other server on this network is turned away."
        checked={!pairing.unpaired_access}
        disabled={!enabled}
        onChange={(only) => {
          change('change who can play', { unpaired_access: !only });
        }}
      />
      <details
        className="settings__more"
        onToggle={(event) => {
          // Not kept on the screen, nor read before someone wants it.
          if (!event.currentTarget.open) setToken(undefined);
        }}
      >
        <summary>Pair with a token instead</summary>
        <div className="settings__steps">
          <p className="settings__hint">
            Some servers take a token in place of a code. Whoever has it can pair at any time, so
            keep it like a password.
          </p>
          {token ? (
            <CopyCode text={token} what="token" />
          ) : (
            <button
              type="button"
              className="button"
              disabled={!enabled}
              onClick={() =>
                void action.run('read the token', async () => {
                  const answer = await store.api.get('/receivers/{id}/pairing/token', {
                    path: { id },
                  });
                  setToken(answer.token);
                })
              }
            >
              Show token
            </button>
          )}
        </div>
      </details>
    </div>
  );
}
