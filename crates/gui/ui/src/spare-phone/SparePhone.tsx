import { useId, useState } from 'react';
import type { FormEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../api';
import type { ApiClient } from '../api';
import { EmptyState } from '../components/EmptyState';
import { View } from '../components/View';
import { phoneApp } from '../phone';
import { href } from '../shell/router';
import { useRead } from '../views/room/useRead';
import { Needs } from './Needs';
import { needs } from './missing';
import { stay, useStayDetails } from './stay';
import './spare-phone.css';

/** As Android's side takes it. */
const NAME_LENGTH = 60;
const STEREO = 'stereo_zone';

const readInfo = (api: ApiClient) => api.get('/info');

/** `#/room/spare-phone`, in the Android app: makes this phone a speaker for good. */
export function SparePhone() {
  const id = useId();
  const store = useDaemonStore();
  const speakers = useDaemonState((s) => s.layout?.speakers);
  const info = useRead(readInfo).data;
  const port = info?.speaker_port;
  const now = useStayDetails();
  const [mode, setMode] = useState('');
  const [name, setName] = useState(now.name);

  const back = (
    <a className="button" href={href('room')}>
      Back to Room
    </a>
  );
  if (!phoneApp()) {
    return (
      <EmptyState title="Only in the Android app" action={back}>
        Open this on the phone that should be a speaker.
      </EmptyState>
    );
  }
  const first = speakers?.[0];
  const chosen = mode || (first ? `channel:${first.id}` : STEREO);

  const start = (event: FormEvent) => {
    event.preventDefault();
    if (!port) return;
    const speaker = speakers?.find((s) => `channel:${s.id}` === chosen)?.name;
    stay({
      address: store.daemon.address,
      port,
      mode: chosen,
      name: name.trim() || now.name,
      ...(speaker ? { speaker } : {}),
    });
  };

  return (
    <View title="Spare phone" actions={back}>
      <form className="spare-phone" onSubmit={start}>
        <p>
          A phone or tablet that nobody uses can stay a speaker. It starts by itself with the phone,
          and comes back when the Wi-Fi or the computer was away.
        </p>
        <div className="room-field">
          <label htmlFor={`${id}-mode`}>It plays</label>
          <select
            id={`${id}-mode`}
            value={chosen}
            onChange={(event) => {
              setMode(event.target.value);
            }}
          >
            {speakers?.map((s) => (
              <option key={s.id} value={`channel:${s.id}`}>
                {s.name}
              </option>
            ))}
            <option value={STEREO}>Everything, in stereo</option>
          </select>
        </div>
        <div className="room-field">
          <label htmlFor={`${id}-name`}>Name</label>
          <input
            id={`${id}-name`}
            value={name}
            maxLength={NAME_LENGTH}
            autoComplete="off"
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        </div>
        {needs(now).length ? (
          <section aria-labelledby={`${id}-needs`}>
            <h2 id={`${id}-needs`}>So that it plays on with nobody near it</h2>
            <Needs now={now} />
          </section>
        ) : (
          <p>Android lets it start by itself and play while the phone sleeps.</p>
        )}
        {info && !port ? (
          <p className="room-hint" role="status">
            {port === undefined ? (
              'This needs a newer Audio Ninja on the computer.'
            ) : (
              <>
                First start the daemon on the computer with{' '}
                <code>--speaker-port 4850 --timesync-port 4851</code>.
              </>
            )}
          </p>
        ) : null}
        <button type="submit" className="button button--main" disabled={!port || !speakers}>
          Make it a speaker
        </button>
        <p className="room-hint">
          The phone then shows only that. To use it as a remote again, hold the button there for two
          seconds.
        </p>
      </form>
    </View>
  );
}
