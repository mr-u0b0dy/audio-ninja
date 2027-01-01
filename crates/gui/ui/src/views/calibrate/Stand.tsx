import { useId, useState } from 'react';

import { useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import {
  PLACES,
  describeAngle,
  describeDistance,
  isFound,
  movedTo,
  parseDistance,
  placesToGo,
} from '../../calibration/placement';
import type { MicPlace, Placement, Use } from '../../calibration/placement';
import { isPhone, sentence } from '../../calibration/run';
import { RoomPlan } from '../../room/RoomPlan';
import type { Action } from '../room/useAction';
import { formatNumber } from '../room/words';
import { PhoneWait } from './PhoneWait';
import { usePhoneMic } from './usePhoneMic';

type LayoutSpeaker = Schemas['LayoutSpeaker'];

/**
 * Where the speakers stand: worked out from the calibration, one distance measured by tape, and
 * two more places for the microphone. The layout stays as it is until "Move the speakers".
 */
export function Stand({
  placement,
  layout,
  input,
  disabled,
  action,
}: {
  placement: Placement;
  /** What the calibration listened with. The other places use it too. */
  input?: string | null | undefined;
  layout: Pick<Schemas['SpeakerLayout'], 'name' | 'speakers'>;
  disabled: boolean;
  action: Action;
}) {
  const id = useId();
  const { compared } = placement;
  return (
    <section className="calibrate-part stand" aria-labelledby={id}>
      <h2 id={id}>Where your speakers stand</h2>
      <p>
        The sound that goes to a speaker depends on where your layout has it. The microphone can
        find out where it really stands. Nothing moves before you say so.
      </p>
      {compared.length === 0 ? (
        <p>
          This needs speakers that are wired to this computer. All others have a delay of their own,
          which sounds like distance.
        </p>
      ) : (
        <>
          <div className="calibrate-columns">
            <Distances {...{ placement, layout, disabled, action }} />
            <Directions {...{ placement, input, disabled, action }} />
          </div>
          <Found {...{ placement, layout, disabled, action }} />
        </>
      )}
    </section>
  );
}

function Distances({
  placement: { compared, known },
  layout,
  disabled,
  action,
}: Parameters<typeof Stand>[0]) {
  const id = useId();
  const store = useDaemonStore();
  const [speaker, setSpeaker] = useState(known?.speaker_id ?? compared[0] ?? '');
  const [typed, setTyped] = useState(known ? describeDistance(known.distance_m) : '');
  const [bad, setBad] = useState(false);
  const chosen = compared.includes(speaker) ? speaker : (compared[0] ?? '');

  return (
    <form
      className="calibrate-part"
      aria-labelledby={`${id}-title`}
      onSubmit={(event) => {
        event.preventDefault();
        const metres = parseDistance(typed);
        setBad(metres === null);
        if (metres === null) return;
        const body = { speaker_id: chosen, distance_m: metres };
        void action.run('work out the distances', () =>
          store.api.post('/placement/known', { body }),
        );
      }}
    >
      <h3 id={`${id}-title`}>Distances</h3>
      <p>
        Measure one speaker with a tape, from the microphone at your seat to its front. The others
        follow from when their sound arrived.
      </p>
      <div className="stand-tape">
        <div className="calibrate-field">
          <label htmlFor={`${id}-speaker`}>Speaker</label>
          <select
            id={`${id}-speaker`}
            value={chosen}
            disabled={disabled}
            onChange={(event) => {
              setSpeaker(event.target.value);
            }}
          >
            {layout.speakers
              .filter((s) => compared.includes(s.id))
              .map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name}
                </option>
              ))}
          </select>
        </div>
        <div className="calibrate-field">
          <label htmlFor={`${id}-metres`}>Metres</label>
          <input
            id={`${id}-metres`}
            inputMode="decimal"
            autoComplete="off"
            value={typed}
            disabled={disabled}
            aria-invalid={bad}
            aria-describedby={bad ? `${id}-problem` : undefined}
            onChange={(event) => {
              setTyped(event.target.value);
              setBad(false);
            }}
          />
        </div>
      </div>
      {bad ? (
        <p id={`${id}-problem`} className="stand-problem" role="alert">
          A distance in metres, such as 2.4.
        </p>
      ) : null}
      <button type="submit" className="button" disabled={disabled || action.busy}>
        Work out the distances
      </button>
    </form>
  );
}

function Directions({
  placement,
  input,
  disabled,
  action,
}: Pick<Parameters<typeof Stand>[0], 'placement' | 'input' | 'disabled' | 'action'>) {
  const id = useId();
  const store = useDaemonStore();
  const phone = usePhoneMic();
  /** Where the phone is being put now. */
  const [next, setNext] = useState<MicPlace>('seat');
  const byPhone = isPhone(input);
  const waiting = phone !== null && phone.step !== 'off';
  const { run, place, places, compared } = placement;
  const listen = (from: MicPlace, level_db?: number) => {
    const body = level_db === undefined ? { place: from } : { place: from, level_db };
    const begin = () =>
      action.run('start measuring', () => store.api.post('/placement/measure', { body }));
    if (byPhone && phone) {
      setNext(from);
      phone.measure(begin);
    } else {
      void begin();
    }
  };
  const louder = run.louder_db;
  const level = run.request?.level_db;

  return (
    <div className="calibrate-part" role="group" aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`}>Directions</h3>
      {compared.length < 2 ? (
        <p>These need two speakers on one output, to compare them.</p>
      ) : byPhone && phone?.id !== input ? (
        <p>A phone listened at the seat. Go on in the app on that phone.</p>
      ) : (
        <>
          <p>
            Move the microphone, measure, and move it to the next place. Use a tape, keep it at the
            same height, and don’t sit in its way. Left and right are as you sit there.
            {byPhone
              ? ' Turn the phone the same way each time: what counts is its lower edge.'
              : null}
          </p>
          <ol className="stand-places">
            {placesToGo(placement).map((to) => {
              const done = places.includes(to);
              const where = PLACES[to];
              return (
                <li key={to}>
                  <span>
                    {where.charAt(0).toUpperCase()}
                    {where.slice(1)}
                    {done ? <span className="calibrate-hint"> · measured</span> : null}
                  </span>
                  <button
                    type="button"
                    className="button button--small"
                    aria-label={`${done ? 'Measure again' : 'Measure'} ${where}`}
                    disabled={disabled || action.busy || waiting}
                    onClick={() => {
                      listen(to);
                    }}
                  >
                    {done ? 'Again' : 'Measure'}
                  </button>
                </li>
              );
            })}
          </ol>
          {phone && (waiting || phone.problem) ? (
            <PhoneWait phone={phone}>{PLACES[next]}</PhoneWait>
          ) : null}
          {run.state === 'failed' && run.error && place && !waiting ? (
            <div className="calibrate-note" role="alert">
              <strong>The measurement stopped.</strong> {sentence(run.error, [])}
              {louder !== null && level !== undefined ? (
                <button
                  type="button"
                  className="button"
                  disabled={disabled || action.busy}
                  onClick={() => {
                    listen(place, louder);
                  }}
                >
                  Measure {formatNumber(louder - level, 0)} dB louder
                </button>
              ) : null}
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}

/** What was found, beside what the layout says, and the room as it would be. */
function Found({ placement, layout, disabled, action }: Parameters<typeof Stand>[0]) {
  const store = useDaemonStore();
  const [skipped, setSkipped] = useState<readonly string[]>([]);
  const [use, setUse] = useState<Use>({ distances: true, directions: true });
  const { run, speakers, problem, notes, can_undo } = placement;
  const placeOf = (id: string) => speakers.find((p) => p.speaker_id === id);
  const distances = speakers.some((p) => p.distance_m !== null);
  const directions = speakers.some((p) => p.azimuth !== null);
  const undo = () => void action.run('undo that', () => store.api.post('/placement/undo'));

  if (!distances && !directions) {
    return problem ? <Problem>{problem}</Problem> : null;
  }
  const moving = layout.speakers.filter(
    (s) => isFound(placeOf(s.id), use) && !skipped.includes(s.id),
  );
  const moved = layout.speakers.map((s) => {
    const place = moving.includes(s) ? placeOf(s.id) : undefined;
    return place ? movedTo(s, place, use) : s;
  });
  const hints = [...(directions ? notes : []), ...run.warnings];

  return (
    <>
      {problem ? <Problem>{problem}</Problem> : null}
      {hints.length ? (
        <div className="calibrate-note">
          <h3>Check before you use this</h3>
          <ul>
            {hints.map((hint) => (
              <li key={hint}>{sentence(hint, layout.speakers)}</li>
            ))}
          </ul>
        </div>
      ) : null}
      <div className="calibrate-columns">
        <div className="calibrate-part">
          <h3>What was found</h3>
          <ul className="calibrate-speakers stand-found">
            {layout.speakers.map((speaker) => {
              const place = placeOf(speaker.id);
              const found = isFound(place, use);
              return (
                <li key={speaker.id}>
                  <label>
                    <input
                      type="checkbox"
                      checked={moving.includes(speaker)}
                      disabled={disabled || !found}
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
                  <span className="stand-values">
                    {place && found ? <Values {...{ speaker, place, use }} /> : null}
                    {place?.problem ? (
                      <span className="calibrate-hint">{sentence(place.problem, [])}</span>
                    ) : null}
                  </span>
                </li>
              );
            })}
          </ul>
          {distances && directions ? (
            <fieldset className="stand-use">
              <legend className="visually-hidden">What to use</legend>
              {(['distances', 'directions'] as const).map((what) => (
                <label key={what}>
                  <input
                    type="checkbox"
                    checked={use[what]}
                    onChange={(event) => {
                      setUse({ ...use, [what]: event.target.checked });
                    }}
                  />
                  Use the {what}
                </label>
              ))}
            </fieldset>
          ) : null}
        </div>
        <div className="calibrate-part">
          <h3>Your room with these places</h3>
          <RoomPlan layout={{ name: layout.name, speakers: moved }} />
        </div>
      </div>
      <div className="calibrate-end">
        <div role="status">
          {can_undo ? (
            <p>
              <strong>Your layout has the new places.</strong> The corrections stay as they are.
            </p>
          ) : null}
        </div>
        {can_undo ? (
          <button
            type="button"
            className="button"
            disabled={disabled || action.busy}
            onClick={undo}
          >
            Put them back
          </button>
        ) : (
          <button
            type="button"
            className="button button--main"
            disabled={disabled || action.busy || moving.length === 0}
            onClick={() => {
              const body = { speakers: moving.map((s) => s.id), ...use };
              void action.run('move the speakers', () =>
                store.api.post('/placement/apply', { body }),
              );
            }}
          >
            Move the speakers
          </button>
        )}
      </div>
    </>
  );
}

function Problem({ children }: { children: string }) {
  return (
    <div className="calibrate-note" role="alert">
      <strong>No directions yet.</strong> {sentence(children, [])}
    </div>
  );
}

/** "37° left, give or take 3° · 1.72 m", and what the layout says now. */
function Values({
  speaker,
  place,
  use,
}: {
  speaker: LayoutSpeaker;
  place: Schemas['SpeakerPlace'];
  use: Use;
}) {
  const to = movedTo(speaker, place, use);
  const angle = use.directions && place.azimuth !== null;
  const far = use.distances && place.distance_m !== null;
  const parts = (s: LayoutSpeaker) =>
    [angle ? describeAngle(s.azimuth) : null, far ? describeDistance(s.distance) : null]
      .filter((part) => part !== null)
      .join(' · ');
  return (
    <>
      <span className="tabular">{parts(to)}</span>
      {angle && place.azimuth_within !== null ? (
        <span className="calibrate-hint tabular">
          Direction estimated, ±{place.azimuth_within}°
        </span>
      ) : null}
      <span className="calibrate-hint tabular">Now {parts(speaker)}</span>
    </>
  );
}
