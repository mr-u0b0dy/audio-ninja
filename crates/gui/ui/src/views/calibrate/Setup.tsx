import { useId, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient, Schemas } from '../../api';
import { TONE, duration, isPhone, microphones, runSeconds, sentence } from '../../calibration/run';
import type { RunStatus } from '../../calibration/run';
import { Slider } from '../../components/Slider';
import { canCarrySpeakers, outputName, wiringOf } from '../../room/wiring';
import type { Action } from '../room/useAction';
import { useRead } from '../room/useRead';
import { formatNumber } from '../room/words';
import { PhoneWait } from './PhoneWait';
import { usePhoneMic } from './usePhoneMic';
import { useWiringSource } from '../../room/useWiringSource';

const readInputs = (api: ApiClient) => api.get('/input/devices');

/** In the list of microphones, where it is no name of one. */
const THIS_PHONE = 'this phone';

/** The microphone, the speakers and the tone. Nothing sounds before Start. */
export function Setup({
  status,
  layout,
  disabled,
  action,
}: {
  status: RunStatus;
  layout: Pick<Schemas['SpeakerLayout'], 'speakers'>;
  disabled: boolean;
  action: Action;
}) {
  const id = useId();
  const store = useDaemonStore();
  const playing = useDaemonState((s) => s.transport?.transport_state === 'Playing');
  const source = useWiringSource(layout);
  const inputs = useRead(readInputs);
  // After a run, what it was started with.
  const { request, louder_db: louder } = status;
  const phone = usePhoneMic();
  const [chosen, setChosen] = useState(() => {
    const last = request?.input_device ?? '';
    return phone && (!request || isPhone(last)) ? THIS_PHONE : last;
  });
  const [skipped, setSkipped] = useState<readonly string[]>(() => {
    const last = request?.speakers;
    return last ? layout.speakers.map((s) => s.id).filter((id) => !last.includes(id)) : [];
  });
  const [seconds, setSeconds] = useState<number>(request?.sweep_seconds ?? TONE.seconds.usual);
  const [level, setLevel] = useState<number>(request?.level_db ?? TONE.level.usual);
  const [repeats, setRepeats] = useState<number>(request?.repeats ?? TONE.repeats.usual);

  const names = inputs.data && microphones(inputs.data);
  // One that was unplugged meanwhile can't be used.
  const byPhone = phone !== null && chosen === THIS_PHONE;
  const microphone = byPhone || names?.includes(chosen) ? chosen : '';
  const wired = source ? wiringOf(source).speakers : [];
  // Wired automatically to a stereo mix (Bluetooth), no speaker has a channel to correct.
  const shared =
    source?.speakers.routing_mode === 'auto'
      ? source.sinks.find((s) => s.id === source.defaultSink)
      : undefined;
  const mix = shared && !canCarrySpeakers(shared) ? outputName(shared).text : null;
  const canPlay = mix === null ? wired.filter((s) => s.state === 'ok') : [];
  const measured = canPlay.filter((s) => !skipped.includes(s.id)).map((s) => s.id);
  const some = measured.length > 0 && measured.length < wired.length;

  const start = (body: Schemas['CalibrationRequest']) => {
    const begin = (input: object = {}) =>
      action.run('start measuring', () =>
        store.api.post('/calibration/start', { body: { ...body, ...input } }),
      );
    if (phone && (body.input_device === undefined ? byPhone : isPhone(body.input_device))) {
      phone.measure((id) => begin({ input_device: id }));
    } else {
      void begin();
    }
  };
  /** Another phone is the microphone, and only its own app can start it. */
  const elsewhere = isPhone(request?.input_device) && request?.input_device !== phone?.id;
  const waiting = phone !== null && phone.step !== 'off';

  return (
    <>
      {status.state === 'failed' && status.error ? (
        <div className="calibrate-note" role="alert">
          <strong>The measurement stopped.</strong> {sentence(status.error, layout.speakers)}{' '}
          Nothing was changed.
          {request && louder !== null && !elsewhere && !waiting ? (
            <button
              type="button"
              className="button"
              disabled={disabled || action.busy || playing}
              onClick={() => {
                start({ ...request, level_db: louder });
              }}
            >
              Measure {formatNumber(louder - request.level_db, 0)} dB louder
            </button>
          ) : null}
        </div>
      ) : (
        <p className="calibrate-said" role="status">
          {status.state === 'cancelled' ? 'Stopped. Nothing was changed.' : null}
        </p>
      )}
      <div className="calibrate-columns">
        <section className="calibrate-part" aria-labelledby={`${id}-mic-title`}>
          <h2 id={`${id}-mic-title`}>Microphone</h2>
          {names?.length === 0 && !phone ? (
            <>
              <p>
                No microphone found. Plug one into the daemon’s computer, then look again. Or use
                the one in your phone: open Calibrate in the Android app.
              </p>
              <button
                type="button"
                className="button"
                disabled={disabled}
                onClick={() => void inputs.reload()}
              >
                Look again
              </button>
            </>
          ) : inputs.problem && !names && !phone ? (
            <>
              <p>Can’t list the microphones: {inputs.problem.message}.</p>
              <button type="button" className="button" onClick={() => void inputs.reload()}>
                Try again
              </button>
            </>
          ) : (
            <>
              <div className="calibrate-field">
                <label htmlFor={`${id}-mic`}>
                  {phone ? 'Listen with' : 'On the daemon’s computer'}
                </label>
                <select
                  id={`${id}-mic`}
                  value={microphone}
                  disabled={disabled || waiting}
                  onChange={(event) => {
                    setChosen(event.target.value);
                  }}
                >
                  {phone ? <option value={THIS_PHONE}>This phone</option> : null}
                  <option value="">The computer’s usual input</option>
                  {names?.map((name) => (
                    <option key={name} value={name}>
                      {name}
                    </option>
                  ))}
                </select>
              </div>
              {byPhone ? (
                <p>
                  Once you press Start, you have time to put the phone at your listening seat, at
                  ear height. Its microphone is usually at the lower edge: leave that free. A phone
                  finds delays and levels, but hears deep bass poorly, so check a subwoofer by ear.
                </p>
              ) : (
                <p>
                  Put it at your listening seat, at ear height, pointing up. Any microphone finds
                  delays and levels; a measurement microphone also gets the EQ right.
                  {phone ? null : ' The Android app can listen with your phone.'}
                </p>
              )}
            </>
          )}
          <details>
            <summary>Tone length, level and repeats</summary>
            <div className="calibrate-tone">
              <Slider
                label="Length"
                text={`${seconds} s`}
                value={seconds}
                min={TONE.seconds.min}
                max={TONE.seconds.max}
                onChange={setSeconds}
              />
              <Slider
                label="Level"
                text={`${formatNumber(level, 0)} dBFS`}
                value={level}
                min={TONE.level.min}
                max={TONE.level.max}
                onChange={setLevel}
              />
              <Slider
                label="Repeats"
                text={repeats === 1 ? 'Once' : `${repeats} times`}
                value={repeats}
                min={TONE.repeats.min}
                max={TONE.repeats.max}
                onChange={setRepeats}
              />
              <p className="calibrate-hint">
                Longer, louder and more tones stand out better from the noise of the room. From
                three on, one that a sudden noise spoils is left out.
              </p>
            </div>
          </details>
        </section>

        <fieldset className="calibrate-part">
          <legend>Speakers to measure</legend>
          <ul className="calibrate-speakers">
            {wired.map((speaker) => (
              <li key={speaker.id}>
                <label>
                  <input
                    type="checkbox"
                    checked={measured.includes(speaker.id)}
                    disabled={disabled || !canPlay.includes(speaker)}
                    onChange={(event) => {
                      setSkipped(
                        event.target.checked
                          ? skipped.filter((s) => s !== speaker.id)
                          : [...skipped, speaker.id],
                      );
                    }}
                  />
                  <span>{speaker.name}</span>
                </label>
                <span className="calibrate-hint">
                  {speaker.state === 'ok' ? null : speaker.problem}
                </span>
              </li>
            ))}
          </ul>
          {some ? (
            <p className="calibrate-hint">
              The ones you leave out keep their delay and level, so they may not line up with the
              rest.
            </p>
          ) : null}
        </fieldset>
      </div>

      {phone && (waiting || phone.problem) ? (
        <PhoneWait phone={phone}>at your listening seat, at ear height</PhoneWait>
      ) : null}
      <div className="calibrate-end">
        {playing ? (
          <>
            <p>Something is playing. Pause it first.</p>
            <button
              type="button"
              className="button"
              disabled={disabled || action.busy}
              onClick={() => void action.run('pause', () => store.api.post('/transport/pause'))}
            >
              Pause
            </button>
          </>
        ) : source && measured.length === 0 ? (
          <p>
            {mix !== null
              ? `All speakers share ${mix}, which plays one stereo mix. Choose another output in Room to measure them one by one.`
              : canPlay.length === 0
                ? 'None of the speakers can play now.'
                : 'Pick a speaker.'}
          </p>
        ) : (
          <p>
            After a moment of quiet, a rising tone plays{' '}
            {repeats === 1 ? 'once' : `${repeats} times`} from each speaker, and once more from the
            first. It is loud, and your volume setting doesn’t change it.
            {measured.length > 0
              ? ` It takes about ${duration(runSeconds(measured.length, seconds, repeats))}.`
              : null}
          </p>
        )}
        <button
          type="button"
          className="button button--main"
          disabled={
            disabled ||
            action.busy ||
            waiting ||
            playing ||
            measured.length === 0 ||
            (names?.length === 0 && !byPhone)
          }
          onClick={() => {
            start({
              speakers: measured,
              ...(microphone && !byPhone ? { input_device: microphone } : {}),
              sweep_seconds: seconds,
              level_db: level,
              repeats,
            });
          }}
        >
          Start measuring
        </button>
      </div>
    </>
  );
}
