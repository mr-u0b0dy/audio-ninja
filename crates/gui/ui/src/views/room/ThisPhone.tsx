import { useCallback, useEffect, useId, useState } from 'react';

import { useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { phoneApp } from '../../phone';
import type { PhoneBridge, PhoneSpeaker } from '../../phone';
import { browserStorage } from '../../storage';
import { NumberField } from './NumberField';
import { useRead } from './useRead';

const LOOK_EVERY_MS = 1_000;
/** Android's question about notifications can stand there for a while. */
const START_LIMIT_MS = 30_000;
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

function describeState({ state, muted, error }: PhoneSpeaker, port?: number | null): string {
  if (error) return `It can’t play: ${error}. It keeps trying.`;
  if (state === 'connecting') {
    return `Waiting for the computer. If it stays like this, let UDP ports ${String(port ?? 4850)} and 4851 in there.`;
  }
  if (muted) return 'Silent for the moment, such as for a call.';
  return state === 'playing' ? 'In time with the room.' : 'Ready. It joins in when music plays.';
}

/** The phone's speaker as it is now, looked at while the app is in front. */
function useSpeaker(phone: PhoneBridge) {
  const [text, setText] = useState(() => phone.speaker());
  /** How often it had ended when someone pressed the button. */
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const now = readSpeaker(text);
  const starting = startedAt !== null && now.state === 'off' && (now.ended ?? 0) === startedAt;

  const look = useCallback(() => {
    if (!document.hidden) setText(phone.speaker());
  }, [phone]);
  useEffect(() => {
    const looking = setInterval(look, LOOK_EVERY_MS);
    return () => {
      clearInterval(looking);
    };
  }, [look]);
  useEffect(() => {
    if (!starting) return;
    const late = setTimeout(() => {
      setStartedAt(null);
    }, START_LIMIT_MS);
    return () => {
      clearTimeout(late);
    };
  }, [starting]);

  return {
    now,
    starting,
    start: (wish: object) => {
      setStartedAt(readSpeaker(phone.speaker()).ended ?? 0);
      phone.playHere(JSON.stringify(wish));
    },
    stop: () => {
      setStartedAt(null);
      phone.stopHere();
      setTimeout(look, 100);
    },
  };
}

function readSpeaker(json: string): PhoneSpeaker {
  try {
    return JSON.parse(json) as PhoneSpeaker;
  } catch {
    return { state: 'off' };
  }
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
