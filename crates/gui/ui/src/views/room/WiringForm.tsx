import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import {
  autoChannels,
  canBeOneSpeaker,
  canCarrySpeakers,
  changeRoutes,
  isOneSpeaker,
  outputName,
  playsMix,
} from '../../room/wiring';
import type { WiredSpeaker, WiringSource } from '../../room/wiring';
import { NumberField } from './NumberField';
import type { Action } from './useAction';
import { listNames } from './words';

const CODECS: Record<Schemas['SinkCodec'], string> = {
  pcm: 'Uncompressed',
  flac: 'FLAC, no loss',
  opus: 'Opus, for weak Wi-Fi',
};

/** The output, channel, trim and delay of one speaker. Nothing changes until it is saved. */
export function WiringForm({
  speaker,
  source,
  action,
  enabled,
  onDone,
}: {
  speaker: WiredSpeaker;
  source: WiringSource;
  action: Action;
  enabled: boolean;
  onDone: () => void;
}) {
  const store = useDaemonStore();
  const id = useId();
  const start = startOf(speaker, source);
  const [sinkId, setSinkId] = useState(start.sinkId);
  const [channel, setChannel] = useState(start.channel);
  const [trimDb, setTrim] = useState(speaker.trimDb);
  const [delayMs, setDelay] = useState(speaker.delayMs);
  const [chosenCodec, setCodec] = useState<Schemas['SinkCodec'] | null>(null);

  const sink = source.sinks.find((s) => s.id === sinkId);
  const [agreed, setAgreed] = useState(false);
  const [chosenLatency, setLatency] = useState<number | null>(null);

  const bluetooth = sink && canBeOneSpeaker(sink) ? sink : null;
  const latencyMs = chosenLatency ?? bluetooth?.local?.expected_latency_ms ?? 0;
  /** Everything will wait for it from now on, which has to be agreed to. */
  const becomesOne = bluetooth !== null && !isOneSpeaker(bluetooth);
  const channels = bluetooth ? 1 : (sink?.capabilities.max_channels ?? 0);
  const next = changeRoutes(source, speaker.id, {
    sinkId: sinkId || null,
    channel,
    trimDb,
    delayMs,
  });
  const nameOf = (key: string) => source.layout.speakers.find((s) => s.id === key)?.name ?? key;
  const usedBy = (n: number, on = sinkId) =>
    next.routes
      .filter((r) => r.sink_id === on && r.channel === n && r.speaker_id !== speaker.id)
      .map((r) => r.speaker_id);
  const firstFree = (on: string) => {
    const most = source.sinks.find((s) => s.id === on)?.capabilities.max_channels ?? 0;
    const free = Array.from({ length: most }, (_, n) => n).find((n) => !usedBy(n, on).length);
    return free ?? 0;
  };
  const codec = chosenCodec ?? sink?.codec?.selected;
  // The daemon reads "no routes" as "wire automatically", the opposite of silence.
  const nothingLeft = next.routes.length === 0;

  function save(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const bad = event.currentTarget.querySelector<HTMLElement>('[aria-invalid="true"]');
    if (bad) {
      bad.focus();
      return;
    }
    void action
      .run(`wire ${speaker.name}`, async () => {
        if (bluetooth && (becomesOne || chosenLatency !== null)) {
          await store.api.post('/sinks/use', {
            body: {
              sink_id: bluetooth.id,
              use_as: 'one_speaker',
              ...(chosenLatency === null ? {} : { latency_ms: Math.round(chosenLatency) }),
            },
          });
        }
        try {
          await store.api.post('/routing', { body: { routes: next.routes } });
        } catch (reason) {
          if (bluetooth && becomesOne) {
            await store.api.post('/sinks/use', { body: { sink_id: bluetooth.id, use_as: null } });
          }
          throw reason;
        }
        // A Bluetooth output that nothing is wired to any more is a stereo zone again.
        const left = source.sinks.find((s) => s.id === speaker.route?.sink_id && isOneSpeaker(s));
        const unused = left && !next.routes.some((r) => r.sink_id === left.id) ? left : null;
        if (unused) {
          await store.api.post('/sinks/use', { body: { sink_id: unused.id, use_as: null } });
        }
        if (bluetooth ?? unused) {
          await Promise.all([store.refresh('sinkList'), store.refresh('zones')]);
        }
        if (sink?.codec && codec && codec !== sink.codec.selected) {
          await store.api.post('/sinks/codec', { body: { sink_id: sink.id, codec } });
          await store.refresh('sinkList');
        }
      })
      .then((worked) => {
        if (worked) onDone();
      });
  }

  return (
    <form className="wiring-form" aria-label={`Wiring of ${speaker.name}`} onSubmit={save}>
      <div className="room-field wiring-form__output">
        <label htmlFor={`${id}-output`}>Output</label>
        <select
          id={`${id}-output`}
          value={sinkId}
          onChange={(event) => {
            setSinkId(event.target.value);
            setChannel(firstFree(event.target.value));
            setCodec(null);
            setAgreed(false);
            setLatency(null);
          }}
        >
          <option value="">Not wired, silent</option>
          {speaker.state === 'missing' && speaker.route ? (
            <option value={speaker.route.sink_id}>{speaker.output}, not found</option>
          ) : null}
          {source.sinks
            .filter((s) => canCarrySpeakers(s) || canBeOneSpeaker(s) || playsMix(source, s.id))
            .map((s) => {
              const { text, trouble } = outputName(s);
              const busy = playsMix(source, s.id);
              const taken = canBeOneSpeaker(s) ? usedBy(0, s.id) : [];
              if (taken.length) {
                return (
                  <option key={s.id} value={s.id} disabled>
                    {`${text}, plays ${listNames(taken.map(nameOf))}`}
                  </option>
                );
              }
              return (
                <option key={s.id} value={s.id} disabled={busy && s.id !== speaker.route?.sink_id}>
                  {busy ? `${text}, plays its own mix` : trouble ? `${text}, ${trouble}` : text}
                </option>
              );
            })}
        </select>
      </div>
      {channels > 1 ? (
        <div className="room-field">
          <label htmlFor={`${id}-channel`}>Channel</label>
          <select
            id={`${id}-channel`}
            value={channel}
            onChange={(event) => {
              setChannel(Number(event.target.value));
            }}
          >
            {Array.from({ length: channels }, (_, n) => {
              const others = usedBy(n);
              return (
                <option key={n} value={n}>
                  {n + 1}
                  {others.length ? `, also ${others.join(', ')}` : ''}
                </option>
              );
            })}
          </select>
        </div>
      ) : null}
      <NumberField
        label="Trim"
        value={trimDb}
        unit=" dB"
        min={-60}
        max={12}
        step={0.5}
        digits={1}
        onChange={setTrim}
      />
      <NumberField
        label="Delay"
        value={delayMs}
        unit=" ms"
        min={0}
        max={500}
        step={0.1}
        digits={1}
        onChange={setDelay}
      />
      {sink?.codec && codec ? (
        <div className="room-field wiring-form__codec">
          <label htmlFor={`${id}-codec`}>Sent as</label>
          <select
            id={`${id}-codec`}
            value={codec}
            onChange={(event) => {
              setCodec(event.target.value as Schemas['SinkCodec']);
            }}
          >
            {sink.codec.available.map((c) => (
              <option key={c} value={c}>
                {CODECS[c]}
              </option>
            ))}
          </select>
        </div>
      ) : null}
      {bluetooth ? (
        <NumberField
          label="Bluetooth delay"
          value={latencyMs}
          unit=" ms"
          min={0}
          max={350}
          step={10}
          digits={0}
          onChange={setLatency}
        />
      ) : null}
      <div className="wiring-form__end">
        {bluetooth ? (
          <p className="room-hint" id={`${id}-bluetooth`}>
            As one speaker, this adds about {latencyMs} ms to everything: the whole room waits for
            it. Its sync can wander.
            {becomesOne ? ' Otherwise it plays a stereo mix of everything, as a stereo zone.' : ''}
          </p>
        ) : null}
        {becomesOne ? (
          <label className="wiring-form__agree">
            <input
              type="checkbox"
              checked={agreed}
              aria-describedby={`${id}-bluetooth`}
              onChange={(event) => {
                setAgreed(event.target.checked);
              }}
            />
            Use it as one speaker
          </label>
        ) : null}
        {next.silenced.length ? (
          <p className="room-hint">
            This ends the automatic wiring. What {listNames(next.silenced.map(nameOf))} should play
            is no longer shared out to the others, so wire them too.
          </p>
        ) : null}
        {next.dropped.length ? (
          <p className="room-hint">
            The outputs of {listNames(next.dropped.map(nameOf))} aren’t found now, or play a stereo
            mix. Saving forgets their wiring.
          </p>
        ) : null}
        {nothingLeft ? (
          <p className="room-hint">At least one speaker needs an output that is found.</p>
        ) : null}
        <button
          type="submit"
          className="button button--main"
          disabled={
            !enabled || nothingLeft || (Boolean(sinkId) && !sink) || (becomesOne && !agreed)
          }
        >
          Save wiring
        </button>
        <button type="button" className="button" onClick={onDone}>
          Cancel
        </button>
      </div>
    </form>
  );
}

/** What it plays on now; an automatic channel counts, if a route can name it. */
function startOf({ id, route }: WiredSpeaker, source: WiringSource) {
  if (route) return { sinkId: route.sink_id, channel: route.channel };
  const { layout, sinks, defaultSink, speakers } = source;
  const auto = speakers.routing_mode === 'auto' && sinks.find((s) => s.id === defaultSink);
  const channel = autoChannels(source)[layout.speakers.findIndex((s) => s.id === id)] ?? null;
  return auto && canCarrySpeakers(auto) && channel !== null
    ? { sinkId: auto.id, channel }
    : { sinkId: '', channel: 0 };
}
