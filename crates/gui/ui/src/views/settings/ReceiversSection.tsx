import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import { useAction } from '../room/useAction';
import type { Action } from '../room/useAction';
import { receiverRows } from '../sources/receiverRows';
import { ReceiverPairing } from './ReceiverPairing';
import { Section, Switch } from './parts';

const POLICIES: readonly { value: Schemas['TakeoverPolicy']; label: string }[] = [
  { value: 'last_wins', label: 'The new one takes over' },
  { value: 'keep_playing', label: 'What plays goes on' },
];

/** What phones and apps can play to: Sources has the switches too, the rest is only here. */
export function ReceiversSection() {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const view = useDaemonState((s) => s.receivers);
  const action = useAction();
  if (!view?.receivers.length) return null;
  const enabled = live && !action.busy;

  return (
    <Section name="receivers" title="Play from a phone" action={action}>
      <p>
        Let phones and apps send their music here. While one of these is on, any device on this
        network can play to Audio Ninja and change the volume, without the code.
        {view.receivers.some((r) => r.pairing)
          ? ' Sendspin can be kept to servers that you have paired.'
          : null}
      </p>
      <div className="settings__rows">
        {receiverRows(view).map(({ id, label, on, detail, tone }) => {
          const receiver = view.receivers.find((r) => r.id === id);
          // The ways this build doesn't have are in Sources.
          if (on === null || !receiver) return null;
          return (
            <div key={id}>
              <Switch
                label={label}
                detail={
                  tone === 'problem' ? <span className="settings__problem">{detail}</span> : detail
                }
                checked={on}
                disabled={!enabled}
                onChange={(next) =>
                  void action.run(`turn ${label} ${next ? 'on' : 'off'}`, () =>
                    store.api.post('/receivers/{id}', { path: { id }, body: { enabled: next } }),
                  )
                }
              />
              {receiver.pairing && receiver.enabled && receiver.state !== 'error' ? (
                <ReceiverPairing
                  receiver={receiver}
                  pairing={receiver.pairing}
                  action={action}
                  enabled={enabled}
                />
              ) : null}
              <NameAndPort
                key={`${receiver.name} ${receiver.port}`}
                receiver={receiver}
                action={action}
                enabled={enabled}
              />
            </div>
          );
        })}
      </div>
      <fieldset className="settings__choice">
        <legend>When something plays and someone else starts</legend>
        {POLICIES.map(({ value, label }) => (
          <label key={value} className="choices__item">
            <input
              type="radio"
              name="takeover"
              checked={view.policy === value}
              disabled={!enabled}
              onChange={() =>
                void action.run('change that', () =>
                  store.api.post('/receivers', { body: { policy: value } }),
                )
              }
            />
            {label}
          </label>
        ))}
      </fieldset>
    </Section>
  );
}

/** Changing them restarts the receiver, so nothing changes until they are saved. */
function NameAndPort({
  receiver,
  action,
  enabled,
}: {
  receiver: Schemas['Receiver'];
  action: Action;
  enabled: boolean;
}) {
  const store = useDaemonStore();
  const id = useId();
  const [name, setName] = useState(receiver.name);
  const [port, setPort] = useState(String(receiver.port));
  const changed = {
    ...(name.trim() !== receiver.name ? { name: name.trim() } : {}),
    ...(port.trim() !== String(receiver.port) ? { port: Number(port) } : {}),
  };
  const valid = name.trim() !== '' && /^\d+$/.test(port.trim()) && Number(port) <= 65_535;

  function save(event: SubmitEvent) {
    event.preventDefault();
    void action.run(`change ${receiver.label}`, () =>
      store.api.post('/receivers/{id}', { path: { id: receiver.id }, body: changed }),
    );
  }

  return (
    <details className="settings__more">
      <summary>
        Name and port<span className="visually-hidden"> of {receiver.label}</span>
      </summary>
      <form className="settings__add" onSubmit={save}>
        <div className="settings__field">
          <label htmlFor={`${id}-name`}>Name that apps show</label>
          <input
            id={`${id}-name`}
            value={name}
            maxLength={64}
            autoComplete="off"
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        </div>
        <div className="settings__field settings__field--short">
          <label htmlFor={`${id}-port`}>Port</label>
          <input
            id={`${id}-port`}
            value={port}
            inputMode="numeric"
            autoComplete="off"
            onChange={(event) => {
              setPort(event.target.value);
            }}
          />
        </div>
        <button
          type="submit"
          className="button"
          disabled={!enabled || !valid || Object.keys(changed).length === 0}
        >
          Save
        </button>
      </form>
      <p className="settings__hint">Saving restarts it, which stops what it plays.</p>
    </details>
  );
}
