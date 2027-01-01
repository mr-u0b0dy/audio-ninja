import { useId, useState } from 'react';

import { useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { phoneApp } from '../../phone';
import type { PhoneBridge, PhoneSpeaker } from '../../phone';
import { href } from '../../shell/router';
import { browserStorage } from '../../storage';
import { NumberField } from './NumberField';
import { describeState, useSpeaker } from './phoneSpeaker';
import { useRead } from './useRead';

const CHOICE_KEY = 'audio-ninja.this-phone';
const MAX_LATENCY_MS = 350;

const readInfo = (api: ApiClient) => api.get('/info');

type Speakers = readonly Schemas['LayoutSpeaker'][];
type Role = 'binaural' | 'stereo_zone' | 'channel';
interface Choice {
  role: Role;
  /** The speaker it plays as `channel`. */
  speaker: string | null;
  /** Set by hand for Bluetooth headphones. */
  latencyMs: number | null;
}

const ROLES: readonly { role: Role; label: string; detail: string }[] = [
  {
    role: 'binaural',
    label: 'Headphones',
    detail: 'The whole room, every speaker from its own direction.',
  },
  {
    role: 'channel',
    label: 'One speaker of the room',
    detail: 'For a phone connected to a loudspeaker.',
  },
  { role: 'stereo_zone', label: 'Stereo', detail: 'A mix of everything, for another room.' },
];

/** In the Android app: the phone as a speaker of the room. Nowhere else is there anything here. */
export function ThisPhone({ speakers }: { speakers: Speakers }) {
  const phone = phoneApp();
  return phone ? <Panel phone={phone} speakers={speakers} /> : null;
}

function Panel({ phone, speakers }: { phone: PhoneBridge; speakers: Speakers }) {
  const id = useId();
  const store = useDaemonStore();
  const info = useRead(readInfo).data;
  const port = info?.speaker_port;
  const { now, starting, start, stop } = useSpeaker(phone);
  const [choice, setChoice] = useState(readChoice);
  const speaker = speakers.find((s) => s.id === choice.speaker) ?? speakers[0];

  const play = (next: Choice) => {
    if (!port) return;
    const isChannel = next.role === 'channel';
    start({
      address: store.daemon.address,
      port,
      mode: isChannel ? `channel:${speaker?.id ?? ''}` : next.role,
      ...(isChannel && speaker ? { speaker: speaker.name } : {}),
      ...(next.latencyMs === null ? {} : { latency_ms: next.latencyMs }),
    });
  };
  const choose = (change: Partial<Choice>) => {
    const next = { ...choice, ...change };
    setChoice(next);
    browserStorage()?.setItem(CHOICE_KEY, JSON.stringify(next));
    return next;
  };

  const isOn = now.state !== 'off';
  return (
    <section className="room-zones" aria-labelledby={id}>
      <h2 id={id}>This phone</h2>
      {isOn ? (
        <div className="this-phone">
          <p className="this-phone__role">{describeRole(now.mode, speakers)}</p>
          <p className="room-hint" role="status">
            {describeState(now, port)}
          </p>
          {now.mode === 'binaural' && now.output === 'phone' ? (
            <p className="room-hint">
              Plug in headphones: on the phone’s own speaker this mix sounds wrong.
            </p>
          ) : null}
          {now.output === 'bluetooth' ? (
            <>
              <NumberField
                label="Bluetooth delay"
                value={choice.latencyMs ?? now.latency_ms ?? 0}
                unit=" ms"
                min={0}
                max={MAX_LATENCY_MS}
                step={10}
                onChange={(latencyMs) => {
                  play(choose({ latencyMs: Math.round(latencyMs) }));
                }}
              />
              <p className="room-hint">
                More if you hear it after the room, less if you hear it before.
              </p>
            </>
          ) : null}
          <button type="button" className="button" onClick={stop}>
            Stop playing here
          </button>
        </div>
      ) : info && !port ? (
        <p className="room-hint">
          The phone can be a speaker too, in time with the others.{' '}
          {port === undefined ? (
            'That needs a newer Audio Ninja on the computer.'
          ) : (
            <>
              For that, start the daemon on the computer with{' '}
              <code>--speaker-port 4850 --timesync-port 4851</code>. The guide “Your phone as a
              speaker” says where to write it.
            </>
          )}
        </p>
      ) : port ? (
        <form
          className="this-phone"
          onSubmit={(event) => {
            event.preventDefault();
            play(choice);
          }}
        >
          <fieldset className="this-phone__roles">
            <legend className="room-hint">Play here too, in time with the room, as</legend>
            {ROLES.map(({ role, label, detail }) => (
              <label key={role} className="this-phone__option">
                <input
                  type="radio"
                  name="this-phone"
                  checked={choice.role === role}
                  onChange={() => {
                    choose({ role });
                  }}
                />
                <span className="room-zone__text">
                  <span className="room-zone__name">{label}</span>
                  <span className="room-zone__detail">{detail}</span>
                </span>
              </label>
            ))}
          </fieldset>
          {choice.role === 'channel' && speaker ? (
            <div className="room-field">
              <label htmlFor={`${id}-speaker`}>Speaker</label>
              <select
                id={`${id}-speaker`}
                value={speaker.id}
                onChange={(event) => {
                  choose({ speaker: event.target.value });
                }}
              >
                {speakers.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
              </select>
            </div>
          ) : null}
          <button type="submit" className="button button--main" disabled={starting}>
            {starting ? 'Starting…' : 'Play on this phone'}
          </button>
          {starting ? null : <WhyOff now={now} />}
          <p className="room-hint">
            Is it a spare one? It can <a href={href('room', 'spare-phone')}>stay a speaker</a>,
            which starts by itself.
          </p>
          <p className="room-hint">
            This takes more battery than the remote control does. For a long evening, put the phone
            on a charger.
          </p>
        </form>
      ) : null}
    </section>
  );
}

function WhyOff({ now: { why, error } }: { now: PhoneSpeaker }) {
  const text =
    why &&
    {
      unplugged: 'It stopped because the headphones were unplugged.',
      other_app: 'It stopped because another app started to play.',
      quiet: 'It stopped after ten minutes without music.',
      busy: 'The phone is busy, such as with a call. Try again afterwards.',
      failed: `That didn’t work: ${error ?? 'nobody knows why'}.`,
    }[why];
  return (
    <p className="room-hint" role="status">
      {text}
    </p>
  );
}

function describeRole(mode: string | undefined, speakers: Speakers): string {
  if (mode === 'binaural') return 'Playing as headphones';
  if (mode === 'stereo_zone') return 'Playing in stereo';
  const id = mode?.replace(/^channel:/, '');
  return `Playing as ${speakers.find((s) => s.id === id)?.name ?? id ?? 'a speaker'}`;
}

function readChoice(): Choice {
  const first: Choice = { role: 'binaural', speaker: null, latencyMs: null };
  try {
    const kept = JSON.parse(browserStorage()?.getItem(CHOICE_KEY) ?? '{}') as Partial<Choice>;
    return { ...first, ...kept };
  } catch {
    return first;
  }
}
