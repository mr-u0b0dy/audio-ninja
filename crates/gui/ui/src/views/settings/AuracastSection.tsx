import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { href } from '../../shell/router';
import { usePolled } from '../health/usePolled';
import { useAction } from '../room/useAction';
import type { Action } from '../room/useAction';
import { useRead } from '../room/useRead';
import { Section, Switch } from './parts';

type Auracast = Schemas['Auracast'];

const read = (api: ApiClient) => api.get('/auracast');
/** No live event says how the broadcast goes. */
const LOOK_MS = 2000;

/** Only in builds that can broadcast, which are few. */
export function AuracastSection() {
  const { data } = useRead(read);
  return data?.available ? <Broadcast first={data} /> : null;
}

function Broadcast({ first }: { first: Auracast }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const { data, reload } = usePolled(read, LOOK_MS);
  const action = useAction();
  const broadcast = data ?? first;
  const enabled = live && !action.busy;
  const change = (what: string, body: Partial<Auracast> & { code?: string }) =>
    void action.run(what, async () => {
      await store.api.post('/auracast', { body });
      await reload();
    });

  return (
    <Section name="auracast" title="Auracast broadcast (experimental)" action={action}>
      <p>
        Play to any number of Auracast speakers and earbuds near this computer, without pairing
        them.
        {broadcast.code_set ? '' : ' Without a code, anyone near can listen.'}
      </p>
      <Switch
        label="Broadcast"
        detail={
          broadcast.problem === null ? (
            progress(broadcast)
          ) : (
            <span className="settings__problem">{broadcast.problem}</span>
          )
        }
        checked={broadcast.enabled}
        disabled={!enabled}
        onChange={(next) => {
          change(next ? 'broadcast' : 'end the broadcast', { enabled: next });
        }}
      />
      {broadcast.state === 'on_air' ? (
        <p>
          To hear music on it, turn on <strong>Auracast broadcast</strong> in{' '}
          <a href={href('room')}>Room</a>, under Stereo zones.
        </p>
      ) : null}
      <Details
        key={`${broadcast.name} ${broadcast.quality} ${String(broadcast.code_set)}`}
        broadcast={broadcast}
        action={action}
        enabled={enabled}
        save={(body) => {
          change('change the broadcast', body);
        }}
      />
    </Section>
  );
}

function progress({ state, name }: Auracast): string {
  if (state === 'on_air') return `On the air. Devices list it as “${name}”.`;
  if (state === 'starting') return 'Starting.';
  return 'The computer’s own sound and its Bluetooth stop for a moment when you turn it on or off.';
}

/** Changing them interrupts the broadcast, so nothing changes until they are saved. */
function Details({
  broadcast,
  action,
  enabled,
  save,
}: {
  broadcast: Auracast;
  action: Action;
  enabled: boolean;
  save: (body: { name: string; quality: Auracast['quality']; code?: string }) => void;
}) {
  const id = useId();
  const [name, setName] = useState(broadcast.name);
  const [quality, setQuality] = useState(broadcast.quality);
  const [secret, setSecret] = useState(broadcast.code_set);
  const [code, setCode] = useState('');
  const length = [...name.trim()].length;
  const named = length >= 4 && length <= 32;
  const coded =
    !secret || (code === '' ? broadcast.code_set : /^[!-~][ -~]{2,14}[!-~]$/.test(code));
  const changed =
    name.trim() !== broadcast.name ||
    quality !== broadcast.quality ||
    secret !== broadcast.code_set ||
    (secret && code !== '');

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const sent = secret ? (code === '' ? {} : { code }) : { code: '' };
    save({ name: name.trim(), quality, ...sent });
  }

  return (
    <details className="settings__more">
      <summary>Name, code and quality</summary>
      <form className="settings__add" onSubmit={submit}>
        <div className="settings__field">
          <label htmlFor={`${id}-name`}>Name that devices list (4 to 32 characters)</label>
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
        <div className="settings__field">
          <label htmlFor={`${id}-quality`}>Quality</label>
          <select
            id={`${id}-quality`}
            value={quality}
            onChange={(event) => {
              setQuality(event.target.value === 'high' ? 'high' : 'standard');
            }}
          >
            <option value="high">High, for most speakers and earbuds</option>
            <option value="standard">Standard, for hearing aids too</option>
          </select>
        </div>
        <label className="choices__item">
          <input
            type="checkbox"
            checked={secret}
            onChange={(event) => {
              setSecret(event.target.checked);
            }}
          />
          Listeners need a code
        </label>
        {secret ? (
          <div className="settings__field">
            <label htmlFor={`${id}-code`}>
              {broadcast.code_set ? 'New code (empty keeps the old one)' : 'Code'}
            </label>
            <input
              id={`${id}-code`}
              value={code}
              maxLength={16}
              autoComplete="off"
              aria-describedby={`${id}-code-hint`}
              onChange={(event) => {
                setCode(event.target.value);
              }}
            />
            <span id={`${id}-code-hint`} className="settings__hint">
              4 to 16 letters without accents, digits or signs
            </span>
          </div>
        ) : null}
        <button
          type="submit"
          className="button"
          disabled={!enabled || action.busy || !named || !coded || !changed}
        >
          Save
        </button>
      </form>
      <p className="settings__hint">
        Saving interrupts the broadcast and the computer’s Bluetooth while it is on.
      </p>
    </details>
  );
}
