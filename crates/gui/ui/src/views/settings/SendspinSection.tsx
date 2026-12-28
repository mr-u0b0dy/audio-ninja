import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { usePolled } from '../health/usePolled';
import { useAction } from '../room/useAction';
import type { Action } from '../room/useAction';
import { Section } from './parts';

type Player = Schemas['SendspinPlayer'];

const readPlayers = (api: ApiClient) => api.get('/sendspin/players');
/** No live event says how pairing goes. */
const LOOK_MS = 1500;

/** The Sendspin players that Audio Ninja can play on, to pair them. */
export function SendspinSection() {
  const { data, reload } = usePolled(readPlayers, LOOK_MS);
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const action = useAction();
  if (!data?.enabled || data.players.length === 0) return null;

  return (
    <Section name="sendspin" title="Sendspin players" action={action}>
      <p>
        Speakers and apps that Audio Ninja can play on. Pairing lets each know the other for sure,
        and some play only then.
      </p>
      <ul className="settings__list settings__rows">
        {data.players.map((player) => (
          <PlayerRow
            key={player.id}
            player={player}
            action={action}
            enabled={live && !action.busy}
            reload={reload}
          />
        ))}
      </ul>
    </Section>
  );
}

function stateOf({ connected, paired, forgot, unpaired_access, takes_code, takes_token }: Player) {
  if (forgot) return 'It no longer knows Audio Ninja: pair it again';
  if (paired) return connected ? 'Paired' : 'Paired, not connected';
  if (!connected) return 'Not paired, not connected';
  if (!takes_code && !takes_token) return 'Plays without pairing, which it doesn’t have';
  return unpaired_access ? 'Not paired, plays anyway' : 'Plays only once paired';
}

function PlayerRow({
  player,
  action,
  enabled,
  reload,
}: {
  player: Player;
  action: Action;
  enabled: boolean;
  reload: () => Promise<void>;
}) {
  const store = useDaemonStore();
  const [byToken, setByToken] = useState(false);
  const { id, name, connected, paired, forgot, pairing } = player;
  const path = { id };
  const busy = pairing !== undefined && pairing.state !== 'failed';
  const run = (what: string, call: () => Promise<unknown>) =>
    void action.run(what, async () => {
      await call();
      await reload();
    });
  const pair = (body: { token?: string; code?: string }) => {
    setByToken(false);
    run(`pair ${name}`, () => store.api.post('/sendspin/players/{id}/pairing', { path, body }));
  };
  const canPair = connected && (!paired || forgot) && !busy && !byToken;

  return (
    <li className="settings__player">
      <div className="settings__player-row">
        <span className="settings-switch__text">
          <span className="settings__name">{name}</span>
          <span className="settings__hint">{stateOf(player)}</span>
        </span>
        {canPair && player.takes_code ? (
          <button
            type="button"
            className="button"
            disabled={!enabled}
            aria-label={`Pair ${name}`}
            onClick={() => {
              pair({});
            }}
          >
            Pair
          </button>
        ) : null}
        {canPair && player.takes_token ? (
          <button
            type="button"
            className="button"
            disabled={!enabled}
            aria-label={`Pair ${name} with a token`}
            onClick={() => {
              setByToken(true);
            }}
          >
            Use a token
          </button>
        ) : null}
        {busy || byToken ? (
          <button
            type="button"
            className="button"
            aria-label={`Stop pairing ${name}`}
            disabled={!enabled}
            onClick={() => {
              if (byToken) setByToken(false);
              else
                run(`stop pairing ${name}`, () =>
                  store.api.delete('/sendspin/players/{id}/pairing', { path }),
                );
            }}
          >
            Cancel
          </button>
        ) : paired ? (
          <button
            type="button"
            className="button"
            disabled={!enabled}
            aria-label={`Unpair ${name}`}
            onClick={() => {
              run(`unpair ${name}`, () => store.api.delete('/sendspin/players/{id}', { path }));
            }}
          >
            Unpair
          </button>
        ) : null}
      </div>
      <div role="status" className="settings__steps">
        <Says pairing={pairing} />
      </div>
      {byToken ? (
        <Secret
          label="The player’s token"
          enabled={enabled}
          onSend={(token) => {
            pair({ token });
          }}
        />
      ) : pairing?.state === 'enter_code' ? (
        <Secret
          // Another code after a wrong one.
          key={pairing.wrong_codes}
          label={`Code, ${pairing.digits ?? 6} digits`}
          digits
          enabled={enabled}
          onSend={(code) => {
            pair({ code });
          }}
        />
      ) : null}
    </li>
  );
}

function Says({ pairing }: { pairing: Player['pairing'] }) {
  switch (pairing?.state) {
    case undefined:
      return null;
    case 'waiting':
      return <p>{pairing.message ? `It says: ${pairing.message}` : 'Waiting for the player…'}</p>;
    case 'checking':
      return <p>Checking the code…</p>;
    case 'failed':
      return <p className="settings__problem">Not paired: {pairing.reason}</p>;
    case 'enter_code':
      return (
        <p>
          {pairing.wrong_codes ? 'That code was wrong. ' : null}
          {pairing.dynamic
            ? 'Type the code that the player shows or says now.'
            : 'Type the code that is printed on the player or its papers.'}
        </p>
      );
  }
}

function Secret({
  label,
  digits = false,
  enabled,
  onSend,
}: {
  label: string;
  digits?: boolean;
  enabled: boolean;
  onSend: (typed: string) => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState('');

  function send(event: SubmitEvent) {
    event.preventDefault();
    onSend(typed.trim());
  }

  return (
    <form className="settings__add" onSubmit={send}>
      <div className="settings__field">
        <label htmlFor={id}>{label}</label>
        <input
          id={id}
          value={typed}
          inputMode={digits ? 'numeric' : 'text'}
          autoComplete="off"
          spellCheck={false}
          onChange={(event) => {
            setTyped(event.target.value);
          }}
        />
      </div>
      <button type="submit" className="button" disabled={!enabled || typed.trim() === ''}>
        Send
      </button>
    </form>
  );
}
