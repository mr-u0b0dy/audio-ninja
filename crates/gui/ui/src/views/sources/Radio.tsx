import { useEffect, useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import { browserStorage } from '../../storage';
import { IconButton, Row } from './Row';
import { playNow } from './play';
import {
  addStation,
  describeStation,
  learnStation,
  loadStations,
  readStationUrl,
  saveStations,
} from './stations';
import type { Station } from './stations';
import type { Action } from '../room/useAction';

/** Stations by their stream's address, kept on this device. */
export function Radio({ act }: { act: Action }) {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const stream = useDaemonState((s) => s.transport?.stream);
  const playing = useDaemonState((s) => s.transport?.transport_state === 'Playing');
  const channels = useDaemonState((s) => s.transport?.channels ?? 0);
  const [stations, setStations] = useState(() => loadStations(browserStorage()));
  const [typed, setTyped] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [connecting, setConnecting] = useState<string | null>(null);
  const id = useId();

  // Adjusted while rendering, as React asks for state that follows other state.
  const learnt = stream ? learnStation(stations, stream, channels) : stations;
  if (learnt !== stations) setStations(learnt);
  useEffect(() => {
    saveStations(browserStorage(), stations);
  }, [stations]);

  function add(event: SubmitEvent) {
    event.preventDefault();
    const read = readStationUrl(typed);
    if ('problem' in read) {
      setProblem(read.problem);
      return;
    }
    setProblem(null);
    setTyped('');
    setStations((s) => addStation(s, read.url));
  }

  async function play(station: Station) {
    const { title } = describeStation(station);
    setConnecting(station.url);
    await act.run(`play ${title}`, async () => {
      // Once in the queue is enough, however often it is played.
      const queued = store.getState().queue?.items.find((i) => i.url === station.url);
      if (queued) await store.api.post('/queue/play', { body: { id: queued.id } });
      else await playNow(store, { url: station.url, title });
    });
    setConnecting(null);
  }

  return (
    <section className="sources__section" aria-labelledby="sources-radio">
      <h2 id="sources-radio">Internet radio</h2>
      {stations.length > 0 ? (
        <ul className="source-list">
          {stations.map((station) => {
            const { title, detail } = describeStation(station);
            const on = playing && stream?.url === station.url && stream.state === 'playing';
            return (
              <li key={station.url} className="source-row">
                <Row
                  title={title}
                  detail={on ? 'Playing now' : detail}
                  tone={on ? 'live' : 'quiet'}
                />
                {on ? null : (
                  <button
                    type="button"
                    className="button"
                    aria-label={`${connecting === station.url ? 'Connecting…' : 'Play'} ${title}`}
                    disabled={!live || connecting !== null}
                    onClick={() => void play(station)}
                  >
                    {connecting === station.url ? 'Connecting…' : 'Play'}
                  </button>
                )}
                <IconButton
                  icon="close"
                  label={`Remove ${title}`}
                  onPress={() => {
                    setStations((s) => s.filter((other) => other.url !== station.url));
                  }}
                />
              </li>
            );
          })}
        </ul>
      ) : (
        <p className="sources__hint">
          No stations yet. A station’s website often has the address of its stream, or a link that
          ends in .m3u or .pls. MP3 and AAC work; AAC+ doesn’t.
        </p>
      )}
      <form className="sources__field" noValidate onSubmit={add}>
        <label htmlFor={id}>Add a station</label>
        <div className="sources__inline">
          <input
            id={id}
            value={typed}
            inputMode="url"
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="Paste a stream URL"
            aria-invalid={problem !== null}
            aria-describedby={problem ? `${id}-problem` : undefined}
            onChange={(event) => {
              setTyped(event.target.value);
            }}
          />
          <button type="submit" className="button button--strong">
            Add
          </button>
        </div>
        {problem ? (
          <p id={`${id}-problem`} className="sources__problem" role="alert">
            {problem}
          </p>
        ) : null}
      </form>
    </section>
  );
}
