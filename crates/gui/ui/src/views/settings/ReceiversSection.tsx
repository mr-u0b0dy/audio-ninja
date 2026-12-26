import { useDaemonState, useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import { useAction } from '../room/useAction';
import { Section, Switch } from './parts';

const POLICIES: readonly { value: Schemas['TakeoverPolicy']; label: string }[] = [
  { value: 'last_wins', label: 'The new one takes over' },
  { value: 'keep_playing', label: 'What plays goes on' },
];

/** What phones and apps can play to. Off until turned on here (D3). */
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
      </p>
      <div className="settings__rows">
        {view.receivers.map((receiver) => (
          <Switch
            key={receiver.id}
            label={receiver.label}
            detail={<Detail receiver={receiver} sender={senderOf(view, receiver.id)} />}
            checked={receiver.enabled}
            disabled={!enabled}
            onChange={(on) =>
              void action.run(`turn ${receiver.label} ${on ? 'on' : 'off'}`, () =>
                store.api.post('/receivers/{id}', {
                  path: { id: receiver.id },
                  body: { enabled: on },
                }),
              )
            }
          />
        ))}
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

const senderOf = ({ active }: Schemas['ReceiversView'], id: string) =>
  active?.receiver === id ? (active.sender.name ?? active.sender.address) : null;

function Detail({ receiver, sender }: { receiver: Schemas['Receiver']; sender: string | null }) {
  const { state, name, last_error, warning } = receiver;
  if (state === 'error') {
    return (
      <span className="settings__problem">Can’t start: {last_error ?? 'no reason given'}</span>
    );
  }
  if (state === 'off') return `Off. Apps would see it as “${name}”`;
  return (
    <>
      {state === 'active' && sender ? `Playing from ${sender}` : `On. Apps see it as “${name}”`}
      {warning ? <span className="settings__problem">. {warning}</span> : null}
    </>
  );
}
